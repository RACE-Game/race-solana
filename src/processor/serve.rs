use borsh::BorshDeserialize;
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    msg,
    program_error::ProgramError,
    program_pack::IsInitialized,
    pubkey::Pubkey,
};

use crate::{
    constants::{MAX_SERVER_NUM, PROFILE_VERSION, SERVER_PROFILE_SEED},
    types::ServeParams,
};
use crate::{
    error::ProcessError,
    processor::misc::pack_state_to_account,
    state::{players, GameState, ServerJoin, ServerState},
};

#[inline(never)]
pub fn process(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    params: ServeParams,
) -> ProgramResult {
    let ServeParams {} = params;
    let account_iter = &mut accounts.iter();

    let payer_account = next_account_info(account_iter)?;
    if !payer_account.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }

    let game_account = next_account_info(account_iter)?;
    if !game_account.is_writable {
        return Err(ProcessError::InvalidAccountStatus)?;
    }

    let players_reg_account = next_account_info(account_iter)?;

    if game_account.data.borrow()[0] != 1 {
        return Err(ProgramError::UninitializedAccount);
    }
    let mut game_state = GameState::try_from_slice(&game_account.try_borrow_data()?)?;

    if players_reg_account.key.ne(&game_state.players_reg_account) {
        return Err(ProcessError::InvalidPlayersRegAccount)?;
    }

    let server_account = next_account_info(account_iter)?;

    if server_account.owner.ne(program_id) {
        return Err(ProgramError::InvalidAccountOwner);
    }

    let server_state = ServerState::try_from_slice(&server_account.try_borrow_data()?)?;

    if !server_state.is_initialized() {
        return Err(ProcessError::ServerAccountNotAvailable)?;
    }
    if server_state.version != PROFILE_VERSION {
        return Err(ProcessError::InvalidProfileVersion)?;
    }

    let expected_server =
        Pubkey::create_with_seed(payer_account.key, SERVER_PROFILE_SEED, program_id)?;
    if server_account.key.ne(&expected_server) || server_state.addr.ne(server_account.key) {
        return Err(ProcessError::InvalidAccountPubkey)?;
    }

    if server_state.owner.ne(payer_account.key) {
        return Err(ProcessError::InvalidOwner)?;
    }

    if game_state
        .servers
        .iter()
        .any(|s| s.addr.eq(payer_account.key))
    {
        return Err(ProcessError::DuplicateServerJoin)?;
    }

    if game_state.servers.len() == MAX_SERVER_NUM {
        return Err(ProcessError::ServerNumberExceedsLimit)?;
    }

    let system_program = next_account_info(account_iter)?;

    if game_state
        .servers
        .iter()
        .any(|s| s.addr.eq(payer_account.key))
    {
        return Err(ProcessError::DuplicateServerJoin)?;
    }

    let new_access_version = game_state.access_version + 1;
    let server_to_join = ServerJoin {
        addr: *payer_account.key,
        endpoint: server_state.endpoint.clone(),
        access_version: new_access_version,
    };

    if game_state.transactor_addr.is_none() || game_state.servers.len() == 0 {
        msg!("Serve as transactor: {}", server_account.key);
        game_state.transactor_addr = Some(*payer_account.key);
    }

    game_state.servers.push(server_to_join);
    game_state.access_version = new_access_version;

    players::set_versions(
        &mut players_reg_account.try_borrow_mut_data()?,
        game_state.access_version,
        game_state.settle_version,
    )?;

    msg!(
        "Server {} joins game {}",
        payer_account.key,
        game_account.key
    );

    pack_state_to_account(game_state, &game_account, &payer_account, &system_program)?;

    Ok(())
}
