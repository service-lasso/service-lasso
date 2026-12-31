"""Bound process-local Cargo inputs for the generated signed-test build."""
import os


def clean(target):
    forbidden = {"RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS",
                 "CARGO_BUILD_RUSTC", "CARGO_BUILD_RUSTC_WRAPPER", "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
                 "CARGO_BUILD_RUSTFLAGS"}
    env = {key: value for key, value in os.environ.items() if key.upper() not in forbidden
           and not key.upper().startswith(("SERVICE_LASSO_", "LASSO_", "CARGO_BIN_EXE_"))}
    env.update(CARGO_TARGET_DIR=str(target), CARGO_BUILD_BUILD_DIR=str(target), CARGO_INCREMENTAL="0")
    return env
