build: lint proxy_account mock_intents

lint:
	@cargo fmt --all
	@cargo clippy --fix --allow-dirty --allow-staged --features=test

proxy_account: contracts/proxy_account
	$(call local_build_wasm,proxy_account,proxy_account,test)

mock_intents: contracts/mock_intents
	$(call local_build_wasm,mock_intents,mock_intents)

count:
	@tokei ./contracts/proxy_account/src/ --files --exclude unit

release:
	$(call build_release_wasm,proxy_account,proxy_account)

clean:
	cargo clean
	rm -rf res/

unittest: build
ifdef TC
	cargo nextest run --package proxy_account $(TC)
else
	cargo nextest run --package proxy_account --lib
endif

test: build
ifdef TF
	cargo nextest run --package proxy_account --test $(TF)
else
	cargo nextest run --package proxy_account --tests
endif

define local_build_wasm
	$(eval PACKAGE_NAME := $(1))
	$(eval WASM_NAME := $(2))
	$(eval FEATURES := $(3))

	@mkdir -p res
	@rustup target add wasm32-unknown-unknown
	@if [ -n "$(FEATURES)" ]; then \
		cargo near build non-reproducible-wasm --manifest-path ./contracts/${PACKAGE_NAME}/Cargo.toml --features=$(FEATURES) --locked --no-abi; \
	else \
		cargo near build non-reproducible-wasm --manifest-path ./contracts/${PACKAGE_NAME}/Cargo.toml --locked --no-abi; \
	fi
	@cp target/near/${WASM_NAME}/$(WASM_NAME).wasm ./res/$(WASM_NAME).wasm
endef

define build_release_wasm
	$(eval PACKAGE_NAME := $(1))
	$(eval WASM_NAME := $(2))

	@mkdir -p res
	@rustup target add wasm32-unknown-unknown
	@cargo near build reproducible-wasm --manifest-path ./contracts/${PACKAGE_NAME}/Cargo.toml
	@cp target/near/${WASM_NAME}/$(WASM_NAME).wasm ./res/$(WASM_NAME)_release.wasm
endef