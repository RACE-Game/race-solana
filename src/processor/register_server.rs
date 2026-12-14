use borsh::BorshDeserialize;
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    msg,
    program_error::ProgramError,
    pubkey::Pubkey,
};

use crate::constants::{PROFILE_VERSION, SERVER_PROFILE_SEED};
use crate::processor::{credentials::validate_credentials, misc::pack_state_to_account};
use crate::types::RegisterServerParams;
use crate::{error::ProcessError, state::ServerState};

#[inline(never)]
pub fn process(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    params: RegisterServerParams,
) -> ProgramResult {
    let account_iter = &mut accounts.iter();

    let owner_account = next_account_info(account_iter)?;
    if !owner_account.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }

    let server_account = next_account_info(account_iter)?;
    if !server_account.is_writable {
        return Err(ProcessError::InvalidAccountStatus)?;
    }

    let system_program = next_account_info(account_iter)?;

    let server_pubkey =
        Pubkey::create_with_seed(owner_account.key, SERVER_PROFILE_SEED, program_id)?;
    if server_pubkey != *server_account.key {
        msg!("Given server account: {}", server_account.key);
        msg!("Expected server account: {}", server_pubkey);
        return Err(ProcessError::InvalidAccountPubkey)?;
    }

    validate_credentials(&params.credentials)?;

    // Credentials of an existing server can't be altered through the normal
    // register path. Rotation has its own owner-signed instruction.
    if server_account.owner.eq(program_id) {
        let data = server_account.try_borrow_data()?;
        if data.iter().any(|byte| *byte != 0) {
            let old_server_state = ServerState::try_from_slice(&data)
                .map_err(|_| ProcessError::InvalidProfileVersion)?;
            if old_server_state.version > PROFILE_VERSION {
                return Err(ProcessError::InvalidProfileVersion)?;
            }
            if old_server_state.credentials.ne(&params.credentials) {
                return Err(ProcessError::InconsistentCredentials)?;
            }
        }
    }

    let server_state = ServerState {
        version: PROFILE_VERSION,
        addr: server_account.key.clone(),
        owner: *owner_account.key,
        endpoint: params.endpoint,
        credentials: params.credentials,
    };

    pack_state_to_account(
        server_state,
        &server_account,
        &owner_account,
        &system_program,
    )?;

    Ok(())
}
