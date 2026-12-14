use borsh::BorshDeserialize;
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    program_error::ProgramError,
    pubkey::Pubkey,
};

use crate::{
    constants::{PROFILE_VERSION, SERVER_PROFILE_SEED},
    error::ProcessError,
    processor::{credentials::validate_credentials, misc::pack_state_to_account},
    state::ServerState,
    types::UpdateServerCredentialsParams,
};

#[inline(never)]
pub fn process(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    params: UpdateServerCredentialsParams,
) -> ProgramResult {
    let account_iter = &mut accounts.iter();
    let owner_account = next_account_info(account_iter)?;
    let server_account = next_account_info(account_iter)?;
    let system_program = next_account_info(account_iter)?;

    if !owner_account.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !server_account.is_writable {
        return Err(ProcessError::InvalidAccountStatus.into());
    }
    if server_account.owner != program_id {
        return Err(ProgramError::InvalidAccountOwner);
    }

    let expected_server =
        Pubkey::create_with_seed(owner_account.key, SERVER_PROFILE_SEED, program_id)?;
    if server_account.key != &expected_server {
        return Err(ProcessError::InvalidAccountPubkey.into());
    }

    validate_credentials(&params.credentials)?;

    let old_state = ServerState::try_from_slice(&server_account.try_borrow_data()?)
        .map_err(|_| ProcessError::InvalidProfileVersion)?;
    if old_state.version != 2 && old_state.version != PROFILE_VERSION {
        return Err(ProcessError::InvalidProfileVersion.into());
    }
    if old_state.owner != *owner_account.key || old_state.addr != *server_account.key {
        return Err(ProcessError::InvalidOwner.into());
    }

    let server_state = ServerState {
        version: PROFILE_VERSION,
        addr: old_state.addr,
        owner: old_state.owner,
        endpoint: old_state.endpoint,
        credentials: params.credentials,
    };

    pack_state_to_account(server_state, server_account, owner_account, system_program)
}

#[cfg(test)]
mod tests {
    use solana_program::system_program;

    use super::*;

    const EC_PUBLIC_DER_LEN: usize = 91;
    const RSA_PUBLIC_DER_LEN: usize = 294;

    fn credentials() -> Vec<u8> {
        let mut raw = Vec::new();
        raw.extend_from_slice(&(EC_PUBLIC_DER_LEN as u32).to_le_bytes());
        raw.extend_from_slice(&[1u8; EC_PUBLIC_DER_LEN]);
        raw.extend_from_slice(&(RSA_PUBLIC_DER_LEN as u32).to_le_bytes());
        raw.extend_from_slice(&[2u8; RSA_PUBLIC_DER_LEN]);
        raw
    }

    fn old_server(version: u8) -> ServerState {
        ServerState {
            version,
            addr: Pubkey::new_unique(),
            owner: Pubkey::new_unique(),
            endpoint: "https://server.example".into(),
            credentials: vec![3; 393],
        }
    }

    fn run(
        old_version: u8,
        owner_is_signer: bool,
    ) -> (Result<(), ProgramError>, ServerState) {
        let program_id = Pubkey::new_unique();
        let owner_key = Pubkey::new_unique();
        let system_key = system_program::id();
        let server_key =
            Pubkey::create_with_seed(&owner_key, SERVER_PROFILE_SEED, &program_id).unwrap();
        let credentials = credentials();
        let old_state = ServerState {
            addr: server_key,
            owner: owner_key,
            ..old_server(old_version)
        };
        let mut server_data = borsh::to_vec(&old_state).unwrap();

        let mut owner_lamports = 1;
        let mut owner_data = [];
        let owner_info = AccountInfo::new(
            &owner_key,
            owner_is_signer,
            false,
            &mut owner_lamports,
            &mut owner_data,
            &system_key,
            false,
            0,
        );
        let mut server_lamports = 1_000_000_000;
        let server_info = AccountInfo::new(
            &server_key,
            false,
            true,
            &mut server_lamports,
            &mut server_data,
            &program_id,
            false,
            0,
        );
        let mut system_lamports = 0;
        let mut system_data = [];
        let system_info = AccountInfo::new(
            &system_key,
            false,
            false,
            &mut system_lamports,
            &mut system_data,
            &system_key,
            false,
            0,
        );

        let result = process(
            &program_id,
            &[owner_info, server_info.clone(), system_info],
            UpdateServerCredentialsParams { credentials },
        );

        let state = ServerState::try_from_slice(&server_info.try_borrow_data().unwrap()).ok();
        (result, state.unwrap_or_default())
    }

    #[test]
    fn rotates_v2_to_v3_and_preserves_server_fields() {
        let (result, state) = run(2, true);
        assert!(result.is_ok());
        assert_eq!(state.version, PROFILE_VERSION);
        assert_eq!(state.endpoint, "https://server.example");
    }

    #[test]
    fn rejects_non_signer_owner() {
        let (result, _) = run(2, false);
        assert_eq!(result.unwrap_err(), ProgramError::MissingRequiredSignature);
    }

    #[test]
    fn rejects_server_versions_above_v3() {
        let (result, _) = run(4, true);
        assert_eq!(
            result.unwrap_err(),
            ProcessError::InvalidProfileVersion.into()
        );
    }
}
