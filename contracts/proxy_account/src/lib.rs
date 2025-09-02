use alloy::primitives::Address;
use near_contract_standards::fungible_token::{core::ext_ft_core, receiver::FungibleTokenReceiver};
use near_sdk::{
    env,
    json_types::U128,
    near, require,
    serde_json::{self, json},
    AccountId, Allowance, Gas, NearToken, Promise, PromiseError, PromiseOrValue, PublicKey,
};
use std::collections::HashMap;
use std::str::FromStr;

use once_cell::sync::Lazy;

pub enum Ecosystem {
    Evm(Address),
    Sol(PublicKey),
}

#[near(serializers = [json])]
pub enum IntentsBusiness {
    Supply,
    Repay,
}

#[near(serializers = [json])]
pub struct IntentsMsg {
    #[serde(rename = "u")]
    pub user_id: String,
    #[serde(rename = "b")]
    pub business: IntentsBusiness,
    #[serde(rename = "k")]
    pub operation_key: Option<String>,
}

pub const ALLOWANCE_FUNCTION_NAMES: &str = "business_action";

pub static BURROWLAND_CONTRACT_ID: Lazy<AccountId> = Lazy::new(|| {
    #[cfg(feature = "test")]
    {
        "contract.dev-burrow.testnet".parse().unwrap()
    }

    #[cfg(not(feature = "test"))]
    "contract.main.burrow.near".parse().unwrap()
});

// map(token_id, extra_decimals)
pub static TOKEN_WHITELIST: Lazy<HashMap<AccountId, u8>> = Lazy::new(|| {
    #[cfg(feature = "test")]
    {
        HashMap::from([
            ("usdtt.fakes.testnet".parse().unwrap(), 12),
            ("usdcc.fakes.testnet".parse().unwrap(), 12),
        ])
    }

    #[cfg(not(feature = "test"))]
    HashMap::from([
        ("usdt.tether-token.near".parse().unwrap(), 12),
        (
            "17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1"
                .parse()
                .unwrap(),
            12,
        ),
    ])
});

#[near(contract_state)]
#[derive(Default)]
pub struct Contract {
    pub user_id: Option<String>,
    pub operation_key: Option<String>,
    pub nonce: u32,
}

#[near]
impl Contract {
    #[private]
    pub fn update_user_id(&mut self, user_id: String) {
        self.user_id = Some(user_id);
    }
}

pub fn string_to_ed25519_pk(pk: &str) -> PublicKey {
    PublicKey::from_str(&format!("ed25519:{}", pk))
        .unwrap_or_else(|_| panic!("Invalid ed25519 pk {}", pk))
}

#[near(serializers = [json])]
pub struct AssetAmount {
    pub token_id: AccountId,
    pub amount: Option<U128>,
    pub max_amount: Option<U128>,
}

#[near(serializers = [json])]
pub enum Action {
    Withdraw(AssetAmount),
    ClientEchoWithdraw {
        client_echo: String,
        asset_amount: AssetAmount,
    },
    IncreaseCollateral(AssetAmount),
    PositionIncreaseCollateral {
        position: String,
        asset_amount: AssetAmount,
    },
    DecreaseCollateral(AssetAmount),
    PositionDecreaseCollateral {
        position: String,
        asset_amount: AssetAmount,
    },
    Borrow(AssetAmount),
    PositionBorrow {
        position: String,
        asset_amount: AssetAmount,
    },
    Repay(AssetAmount),
    PositionRepay {
        position: String,
        asset_amount: AssetAmount,
    },
    Liquidate {
        account_id: AccountId,
        in_assets: Vec<AssetAmount>,
        out_assets: Vec<AssetAmount>,
        position: Option<String>,
        min_token_amounts: Option<Vec<U128>>,
    },
    ForceClose {
        account_id: AccountId,
        position: Option<String>,
        min_token_amounts: Option<Vec<U128>>,
    },
    LiquidateMTPositionDirect {
        pos_owner_id: AccountId,
        pos_id: String,
    },
}

#[near(serializers = [json])]
pub enum BurrowlandTokenReceiverMsg {
    Execute { actions: Vec<Action> },
}

#[near(serializers = [json])]
pub enum TokenReceiverMsg {
    ClientEcho(AccountId),
}

#[near]
impl FungibleTokenReceiver for Contract {
    fn ft_on_transfer(
        &mut self,
        sender_id: AccountId,
        amount: U128,
        msg: String,
    ) -> PromiseOrValue<U128> {
        let token_id = env::predecessor_account_id();
        let extra_decimals = TOKEN_WHITELIST
            .get(&token_id)
            .expect("Unsupported token, please check the token whitelist.");
        if sender_id == *BURROWLAND_CONTRACT_ID {
            let token_receiver_msg: TokenReceiverMsg =
                serde_json::from_str(&msg).expect("Can't parse TokenReceiverMsg");
            match token_receiver_msg {
                TokenReceiverMsg::ClientEcho(target_account) => {
                    Promise::new(token_id.clone())
                        .function_call_weight(
                            "storage_deposit".to_string(),
                            json!({
                                "account_id": target_account,
                                "registration_only": true,
                            })
                            .to_string()
                            .into_bytes(),
                            NearToken::from_yoctonear(1250000000000000000000),
                            Gas::from_gas(0),
                            Default::default(),
                        )
                        .function_call_weight(
                            "ft_transfer".to_string(),
                            json!({
                                "receiver_id": target_account,
                                "amount": amount
                            })
                            .to_string()
                            .into_bytes(),
                            NearToken::from_yoctonear(1),
                            Gas::from_gas(0),
                            Default::default(),
                        );
                    PromiseOrValue::Value(U128(0))
                }
            }
        } else {
            let intents_msg: IntentsMsg =
                serde_json::from_str(&msg).expect("Can't parse IntentsMsg");
            require!(
                self.user_id == Some(intents_msg.user_id),
                "user_id is inconsistent with the stored state"
            );

            self.internal_update_operation_key(&intents_msg.operation_key);

            match intents_msg.business {
                IntentsBusiness::Supply => ext_ft_core::ext(token_id.clone())
                    .with_attached_deposit(NearToken::from_yoctonear(1))
                    .ft_transfer_call(
                        BURROWLAND_CONTRACT_ID.clone(),
                        amount,
                        None,
                        serde_json::to_string(&BurrowlandTokenReceiverMsg::Execute {
                            actions: vec![Action::IncreaseCollateral(AssetAmount {
                                token_id,
                                amount: None,
                                max_amount: None,
                            })],
                        })
                        .unwrap(),
                    )
                    .then(
                        Self::ext(env::current_account_id())
                            .with_static_gas(Gas::from_tgas(10))
                            .with_unused_gas_weight(0)
                            .intents_business_callback(amount),
                    )
                    .into(),
                IntentsBusiness::Repay => ext_ft_core::ext(token_id.clone())
                    .with_attached_deposit(NearToken::from_yoctonear(1))
                    .ft_transfer_call(
                        BURROWLAND_CONTRACT_ID.clone(),
                        amount,
                        None,
                        serde_json::to_string(&BurrowlandTokenReceiverMsg::Execute {
                            actions: vec![Action::Repay(AssetAmount {
                                token_id,
                                amount: None,
                                max_amount: Some(U128(
                                    amount.0 * 10u128.pow(*extra_decimals as u32),
                                )),
                                // max_amount: Some(amount),
                            })],
                        })
                        .unwrap(),
                    )
                    .then(
                        Self::ext(env::current_account_id())
                            .with_static_gas(Gas::from_tgas(10))
                            .with_unused_gas_weight(0)
                            .intents_business_callback(amount),
                    )
                    .into(),
            }
        }
    }
}

#[near]
impl Contract {
    #[private]
    pub fn intents_business_callback(
        business_amount: U128,
        #[callback_result] call_result: Result<U128, PromiseError>,
    ) -> U128 {
        match call_result {
            Ok(used_amount) => U128(business_amount.0.saturating_sub(used_amount.0)),
            Err(_) => business_amount,
        }
    }
}

#[near(serializers = [json])]
pub enum BusinessActionType {
    Borrow {
        token_id: AccountId,
        amount: U128,
        target_account_id: AccountId,
        nonce: u32,
    },
    WithdrawCollateral {
        token_id: AccountId,
        #[serde(skip_serializing_if = "Option::is_none")]
        amount: Option<U128>,
        target_account_id: AccountId,
        nonce: u32,
    },
    WithdrawSupply {
        token_id: AccountId,
        #[serde(skip_serializing_if = "Option::is_none")]
        amount: Option<U128>,
        target_account_id: AccountId,
        nonce: u32,
    },
}

#[near(serializers = [json])]
pub struct Metadata {
    pub user_id: Option<String>,
    pub operation_key: Option<String>,
    pub nonce: u32,
}

#[near]
impl Contract {
    pub fn get_metadata(&self) -> Metadata {
        Metadata {
            user_id: self.user_id.clone(),
            operation_key: self.operation_key.clone(),
            nonce: self.nonce,
        }
    }

    pub fn update_operation_key(&mut self, operation_key: String, signature: String) {
        let ecosystem = self.internal_get_ecosystem();
        let signature_bytes = hex::decode(signature).expect("Invalid signature format");
        match ecosystem {
            Ecosystem::Evm(address) => {
                require!(
                    verify_evm_signature(&address, &operation_key, &signature_bytes),
                    "Invalid evm signature"
                );
            }
            Ecosystem::Sol(public_key) => {
                require!(
                    verify_solana_signature(
                        public_key.as_bytes(),
                        &operation_key,
                        &signature_bytes
                    ),
                    "Invalid sol signature"
                );
            }
        }
        self.internal_update_operation_key(&Some(operation_key));
    }

    #[private]
    pub fn business_action(
        &mut self,
        business_action_type: BusinessActionType,
        signature: String,
    ) -> Promise {
        let ecosystem = self.internal_get_ecosystem();
        let signature_bytes = hex::decode(signature).expect("Invalid signature format");
        match ecosystem {
            Ecosystem::Evm(address) => {
                require!(
                    verify_evm_signature(
                        &address,
                        &serde_json::to_string(&business_action_type).unwrap(),
                        &signature_bytes
                    ),
                    "Invalid evm signature"
                );
            }
            Ecosystem::Sol(public_key) => {
                require!(
                    verify_solana_signature(
                        public_key.as_bytes(),
                        &serde_json::to_string(&business_action_type).unwrap(),
                        &signature_bytes
                    ),
                    "Invalid sol signature"
                );
            }
        }
        match business_action_type {
            BusinessActionType::Borrow {
                token_id,
                amount,
                target_account_id,
                nonce,
            } => {
                require!(nonce == self.nonce, "Invalid nonce");
                self.nonce += 1;
                Promise::new(BURROWLAND_CONTRACT_ID.clone()).function_call_weight(
                    "execute_with_pyth".to_string(),
                    json!({
                        "actions": [
                            Action::Borrow(AssetAmount { token_id: token_id.clone(), amount: Some(amount), max_amount: None }),
                            Action::ClientEchoWithdraw{
                                asset_amount: AssetAmount { token_id, amount: None, max_amount: Some(amount) },
                                client_echo: serde_json::to_string(&TokenReceiverMsg::ClientEcho(target_account_id)).unwrap()
                            }
                        ]
                    })
                    .to_string()
                    .into_bytes(),
                    NearToken::from_yoctonear(1),
                    Gas::from_gas(0),
                    Default::default(),
                )
            }
            BusinessActionType::WithdrawCollateral {
                token_id,
                amount,
                target_account_id,
                nonce,
            } => {
                require!(nonce == self.nonce, "Invalid nonce");
                self.nonce += 1;
                Promise::new(BURROWLAND_CONTRACT_ID.clone()).function_call_weight(
                    "execute_with_pyth".to_string(),
                    json!({
                        "actions": [
                            Action::DecreaseCollateral(AssetAmount { token_id: token_id.clone(), amount, max_amount: None }),
                            Action::ClientEchoWithdraw{
                                asset_amount: AssetAmount { token_id, amount: None, max_amount: amount },
                                client_echo: serde_json::to_string(&TokenReceiverMsg::ClientEcho(target_account_id)).unwrap()
                            }
                        ]
                    })
                    .to_string()
                    .into_bytes(),
                    NearToken::from_yoctonear(1),
                    Gas::from_gas(0),
                    Default::default(),
                )
            }
            BusinessActionType::WithdrawSupply {
                token_id,
                amount,
                target_account_id,
                nonce,
            } => {
                require!(nonce == self.nonce, "Invalid nonce");
                self.nonce += 1;
                Promise::new(BURROWLAND_CONTRACT_ID.clone()).function_call_weight(
                    "execute_with_pyth".to_string(),
                    json!({
                        "actions": [
                            Action::ClientEchoWithdraw{
                                asset_amount: AssetAmount { token_id, amount: None, max_amount: amount },
                                client_echo: serde_json::to_string(&TokenReceiverMsg::ClientEcho(target_account_id)).unwrap()
                            }
                        ]
                    })
                    .to_string()
                    .into_bytes(),
                    NearToken::from_yoctonear(1),
                    Gas::from_gas(0),
                    Default::default(),
                )
            }
        }
    }
}

impl Contract {
    pub fn internal_update_operation_key(&mut self, new_operation_key_option: &Option<String>) {
        match (new_operation_key_option, &self.operation_key.clone()) {
            (Some(new_operation_key), None) => {
                self.operation_key = Some(new_operation_key.clone());
                Promise::new(env::current_account_id()).add_access_key_allowance(
                    string_to_ed25519_pk(new_operation_key),
                    Allowance::Unlimited,
                    env::current_account_id(),
                    ALLOWANCE_FUNCTION_NAMES.to_string(),
                );
            }
            (Some(new_operation_key), Some(current_operation_key)) => {
                if new_operation_key != current_operation_key {
                    self.operation_key = Some(new_operation_key.clone());
                    Promise::new(env::current_account_id())
                        .delete_key(string_to_ed25519_pk(current_operation_key))
                        .add_access_key_allowance(
                            string_to_ed25519_pk(new_operation_key),
                            Allowance::Unlimited,
                            env::current_account_id(),
                            ALLOWANCE_FUNCTION_NAMES.to_string(),
                        );
                }
            }
            _ => {}
        }
    }

    pub fn internal_get_ecosystem(&self) -> Ecosystem {
        let (prefix, address_or_pk) = self
            .user_id
            .as_ref()
            .expect("user_id is empty")
            .split_once(',')
            .expect("Invalid user_id format");
        match prefix {
            "Evm" => Ecosystem::Evm(Address::from_str(address_or_pk).expect("Invalid evm address")),
            "Sol" => Ecosystem::Sol(
                PublicKey::from_str(&format!("ed25519:{}", address_or_pk)).expect("Invalid sol pk"),
            ),
            _ => env::panic_str("message"),
        }
    }
}

pub fn verify_evm_signature(adddress: &Address, message: &str, signature: &[u8]) -> bool {
    let msg_hash = alloy::primitives::eip191_hash_message(message).to_vec();
    let recovered_pk =
        env::ecrecover(&msg_hash, &signature[0..64], signature[64] - 27, true).unwrap();
    let recovered_address = Address::from_raw_public_key(&recovered_pk);
    &recovered_address == adddress
}

pub fn verify_solana_signature(public_key: &[u8], message: &str, signature: &[u8]) -> bool {
    env::ed25519_verify(
        signature.try_into().unwrap(),
        message.as_bytes(),
        public_key.try_into().unwrap(),
    )
}

#[test]
fn test_verify_evm_signature() {
    use alloy::signers::SignerSync;
    let signer = alloy_signer_local::PrivateKeySigner::random();
    let message = b"hello alloy!";
    let signature = signer.sign_message_sync(message).unwrap();
    // println!("Signature: 0x{}", hex::encode(signature.as_bytes()));
    assert!(verify_evm_signature(
        &signer.address(),
        "hello alloy!",
        &signature.as_bytes()
    ));
}

#[test]
fn test_verify_solana_signature() {
    use solana_sdk::signer::{keypair::Keypair, Signer};
    let keypair = Keypair::new();
    let message = b"hello solana!";
    let signature = keypair.sign_message(message);
    assert!(verify_solana_signature(
        &keypair.pubkey().to_bytes(),
        "hello solana!",
        signature.as_array()
    ));
}

#[test]
fn generate_evm_account() {
    let signer = alloy_signer_local::PrivateKeySigner::random();
    println!("{:?}", signer.to_bytes());
    println!("{:?}", signer.public_key());
    println!("{:?}", signer.address());
}

#[test]
fn sign_evm_withdraw_supply_message() {
    use alloy::signers::SignerSync;
    // let add = Address::from_str("0x8bb758c6f42e116037bec5187e97e088c85ee915").unwrap();
    let bytes: [u8; 32] =
        hex::decode("afc80adfd6c6fda22f966dfde487bff7eb72d98cdbde8b49876e6f33e39ff712")
            .unwrap()
            .try_into()
            .expect("must be 32 bytes");
    let signer =
        alloy_signer_local::PrivateKeySigner::from_bytes(&alloy::primitives::B256::from(bytes))
            .unwrap();
    // let message = b"hello alloy!";
    let signature = signer
        .sign_message_sync(
            &serde_json::to_string(&BusinessActionType::WithdrawSupply {
                token_id: "usdcc.fakes.testnet".parse().unwrap(),
                amount: None,
                target_account_id: "mock_intents.testnet".parse().unwrap(),
                nonce: 7,
            })
            .unwrap()
            .into_bytes(),
        )
        .unwrap();
    println!("{:?}", hex::encode(signature.as_bytes()));
}

#[test]
fn sign_evm_withdraw_collateral_message() {
    use alloy::signers::SignerSync;
    // let add = Address::from_str("0x8bb758c6f42e116037bec5187e97e088c85ee915").unwrap();
    let bytes: [u8; 32] =
        hex::decode("afc80adfd6c6fda22f966dfde487bff7eb72d98cdbde8b49876e6f33e39ff712")
            .unwrap()
            .try_into()
            .expect("must be 32 bytes");
    let signer =
        alloy_signer_local::PrivateKeySigner::from_bytes(&alloy::primitives::B256::from(bytes))
            .unwrap();
    // let message = b"hello alloy!";
    let signature = signer
        .sign_message_sync(
            &serde_json::to_string(&BusinessActionType::WithdrawCollateral {
                token_id: "usdtt.fakes.testnet".parse().unwrap(),
                amount: Some(U128(100000000000000000000)),
                target_account_id: "mock_intents.testnet".parse().unwrap(),
                nonce: 8,
            })
            .unwrap()
            .into_bytes(),
        )
        .unwrap();
    println!("{:?}", hex::encode(signature.as_bytes()));
}

#[test]
fn sign_evm_borrow_message() {
    use alloy::signers::SignerSync;
    // let add = Address::from_str("0x8bb758c6f42e116037bec5187e97e088c85ee915").unwrap();
    let bytes: [u8; 32] =
        hex::decode("afc80adfd6c6fda22f966dfde487bff7eb72d98cdbde8b49876e6f33e39ff712")
            .unwrap()
            .try_into()
            .expect("must be 32 bytes");
    let signer =
        alloy_signer_local::PrivateKeySigner::from_bytes(&alloy::primitives::B256::from(bytes))
            .unwrap();
    // let message = b"hello alloy!";
    let signature = signer
        .sign_message_sync(
            &serde_json::to_string(&BusinessActionType::Borrow {
                token_id: "usdcc.fakes.testnet".parse().unwrap(),
                amount: U128(10000000000000000000),
                target_account_id: "mock_intents.testnet".parse().unwrap(),
                nonce: 5,
            })
            .unwrap()
            .into_bytes(),
        )
        .unwrap();
    println!("{:?}", hex::encode(signature.as_bytes()));
}

#[test]
fn sign_operation_key() {
    use alloy::signers::SignerSync;
    // let add = Address::from_str("0x8bb758c6f42e116037bec5187e97e088c85ee915").unwrap();
    let bytes: [u8; 32] =
        hex::decode("afc80adfd6c6fda22f966dfde487bff7eb72d98cdbde8b49876e6f33e39ff712")
            .unwrap()
            .try_into()
            .expect("must be 32 bytes");
    let signer =
        alloy_signer_local::PrivateKeySigner::from_bytes(&alloy::primitives::B256::from(bytes))
            .unwrap();
    // let message = b"hello alloy!";
    let signature = signer
        .sign_message_sync(b"8b45FUpqv7MpkiRRC6f25NuDgHokEekCTAEsjPBjYxSh")
        .unwrap();
    println!("{:?}", hex::encode(signature.as_bytes()));
}

#[test]
fn generate_ed25519_keypair() {
    use solana_sdk::signer::keypair::Keypair;
    use solana_sdk::signer::Signer;
    let keypair = Keypair::new();
    println!("{:?}", keypair.to_base58_string());
    println!("{:?}", keypair.pubkey());
}

#[test]
fn sign_ed25519_msg() {
    use alloy::hex::ToHexExt;
    use solana_sdk::signer::keypair::Keypair;
    use solana_sdk::signer::Signer;
    let keypair = Keypair::from_base58_string(
        "EBWN2QJJu5xsERruDfYF5Y7D67kVGZzdFqcVZUfY9WcwMYv8Hy1fEGsbRpmSPLb8VGzmNZMtN1zJhCb1bjmMRyP",
    );
    let message = b"hello solana!";
    let signature = keypair.sign_message(message);
    println!("{:?}", signature.encode_hex());
}

#[test]
fn generate_intents_msg() {
    println!(
        "{:?}",
        serde_json::to_string(&IntentsMsg {
            user_id: "Evm,8bb758c6f42e116037bec5187e97e088c85ee915".to_string(),
            business: IntentsBusiness::Supply,
            operation_key: Some("8b45FUpqv7MpkiRRC6f25NuDgHokEekCTAEsjPBjYxSh".to_string())
        })
    )
}

#[test]
fn generate_business_action_type() {
    println!(
        "{}",
        serde_json::to_string(&BusinessActionType::WithdrawCollateral {
            token_id: "usdtt.fakes.testnet".parse().unwrap(),
            amount: None,
            target_account_id: "mock_intents.testnet".parse().unwrap(),
            nonce: 0,
        })
        .unwrap()
    )
}
