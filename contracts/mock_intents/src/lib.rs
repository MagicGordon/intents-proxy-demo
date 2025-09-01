use near_contract_standards::fungible_token::core::ext_ft_core;
use near_sdk::{json_types::U128, near, AccountId, NearToken};

#[near(contract_state)]
#[derive(Default)]
pub struct Contract {}

#[near]
impl Contract {
    pub fn send_intents(
        &self,
        token_id: AccountId,
        receiver_id: AccountId,
        amount: U128,
        msg: String,
    ) {
        ext_ft_core::ext(token_id.clone())
            .with_attached_deposit(NearToken::from_yoctonear(1))
            .ft_transfer_call(receiver_id, amount, None, msg);
    }
}
