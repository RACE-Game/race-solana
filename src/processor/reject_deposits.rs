use crate::state::DepositStatus;
use crate::state::players;
use crate::types::RejectDepositsParams;
use crate::{error::ProcessError, state::{GameState, GameStatus}};
use borsh::BorshDeserialize;
use solana_program::pubkey::Pubkey;
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    msg,
    program_error::ProgramError,
};

use super::misc::{
    general_transfer, pack_state_to_account, validate_receiver, validate_token_program,
};

#[inline(never)]
pub fn process(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    params: RejectDepositsParams,
) -> ProgramResult {
    let RejectDepositsParams { reject_deposits } = params;

    let mut account_iter = accounts.iter();

    let transactor_account = next_account_info(&mut account_iter)?;

    let game_account = next_account_info(&mut account_iter)?;

    let players_reg_account = next_account_info(&mut account_iter)?;

    let stake_account = next_account_info(&mut account_iter)?;

    let pda_account = next_account_info(&mut account_iter)?;

    let token_program = next_account_info(&mut account_iter)?;

    let system_program = next_account_info(&mut account_iter)?;

    validate_token_program(token_program)?;

    if !transactor_account.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }

    if game_account.owner.ne(program_id) {
        return Err(ProgramError::InvalidAccountOwner);
    }

    if players_reg_account.owner.ne(program_id) {
        return Err(ProgramError::InvalidAccountOwner);
    }

    let mut game_state = GameState::try_from_slice(&game_account.try_borrow_data()?)?;

    if game_state.game_status.ne(&GameStatus::Initialized) {
        return Err(ProgramError::UninitializedAccount);
    }

    if players_reg_account.key.ne(&game_state.players_reg_account) {
	return Err(ProcessError::InvalidPlayersRegAccount)?;
    }

    let transactor_addr = game_state
        .transactor_addr
        .as_ref()
        .ok_or(ProcessError::MissingTransactorAddress)?;
    if transactor_account.key.ne(transactor_addr) {
        return Err(ProcessError::SignerNotTransactor)?;
    }

    if game_state.stake_account.ne(stake_account.key) {
        return Err(ProcessError::InvalidStakeAccount)?;
    }

    let (pda, bump_seed) =
        Pubkey::find_program_address(&[game_account.key.as_ref()], program_id);
    if pda.ne(pda_account.key) {
        return Err(ProcessError::InvalidPDA)?;
    }

    for reject_deposit in reject_deposits {
        let Some(deposit_index) = game_state
            .deposits
            .iter()
            .position(|d| d.access_version == reject_deposit)
        else {
            msg!(
                "The deposit is not found: {}",
                reject_deposit
            );
            return Err(ProcessError::InvalidRejectDeposit)?;
        };

        if game_state.deposits[deposit_index].status != DepositStatus::Pending {
            msg!(
                "Deposit status is {:?} which is not pending",
                game_state.deposits[deposit_index].status
            );
            return Err(ProcessError::DuplicatedDepositRejection)?;
        }

        let deposit_addr = game_state.deposits[deposit_index].addr;
        let deposit_amount = game_state.deposits[deposit_index].amount;

        let receiver_account = next_account_info(&mut account_iter)?;
        validate_receiver(&deposit_addr, &game_state.token_mint, receiver_account.key)?;

        general_transfer(
            stake_account,
            receiver_account,
            &game_state.token_mint,
            Some(deposit_amount),
            pda_account,
            &[&[game_account.key.as_ref(), &[bump_seed]]],
            token_program,
        )?;

        game_state.deposits[deposit_index].status = DepositStatus::Refunded;

        // The PlayerJoin with the same access_version should be removed as well
        // So the player can later join again

        let mut player_to_remove: Option<usize> = None;
        if let Some((idx, _)) = players::get_player_by_id(&players_reg_account.try_borrow_data()?, reject_deposit)? {
            player_to_remove = Some(idx);
        }

        if let Some(idx) = player_to_remove {
            players::remove_player_by_index(&mut players_reg_account.try_borrow_mut_data()?, idx)?;
        }
    }

    players::set_versions(&mut players_reg_account.try_borrow_mut_data()?, game_state.access_version, game_state.settle_version)?;

    pack_state_to_account(
        game_state,
        &game_account,
        &transactor_account,
        &system_program,
    )?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{GameState, GameStatus, PlayerDeposit};
    use solana_program::system_program;

    #[test]
    fn invalid_receiver_leaves_deposit_pending() {
        let program_id = Pubkey::new_unique();
        let transactor_key = Pubkey::new_unique();
        let game_key = Pubkey::new_unique();
        let players_reg_key = Pubkey::new_unique();
        let stake_key = Pubkey::new_unique();
        let depositor_key = Pubkey::new_unique();
        let mint_key = Pubkey::new_unique();
        let token_program_key = spl_token::id();
        let system_key = system_program::id();
        let (pda_key, _) = Pubkey::find_program_address(&[game_key.as_ref()], &program_id);

        let mut game_state = GameState::default();
        game_state.game_status = GameStatus::Initialized;
        game_state.owner = transactor_key;
        game_state.transactor_addr = Some(transactor_key);
        game_state.players_reg_account = players_reg_key;
        game_state.stake_account = stake_key;
        game_state.token_mint = mint_key;
        game_state.deposits.push(PlayerDeposit {
            addr: depositor_key,
            amount: 100,
            access_version: 1,
            settle_version: 0,
            status: DepositStatus::Pending,
        });
        let mut game_data = borsh::to_vec(&game_state).unwrap();

        let mut transactor_lamports = 0;
        let mut transactor_data = [];
        let transactor_info = AccountInfo::new(
            &transactor_key,
            true,
            false,
            &mut transactor_lamports,
            &mut transactor_data,
            &system_key,
            false,
            0,
        );
        let mut game_lamports = 0;
        let game_info = AccountInfo::new(
            &game_key,
            false,
            true,
            &mut game_lamports,
            &mut game_data,
            &program_id,
            false,
            0,
        );
        let mut players_reg_lamports = 0;
        let mut players_reg_data = [];
        let players_reg_info = AccountInfo::new(
            &players_reg_key,
            false,
            true,
            &mut players_reg_lamports,
            &mut players_reg_data,
            &program_id,
            false,
            0,
        );
        let mut stake_lamports = 0;
        let mut stake_data = [];
        let stake_info = AccountInfo::new(
            &stake_key,
            false,
            true,
            &mut stake_lamports,
            &mut stake_data,
            &program_id,
            false,
            0,
        );
        let mut pda_lamports = 0;
        let mut pda_data = [];
        let pda_info = AccountInfo::new(
            &pda_key,
            false,
            false,
            &mut pda_lamports,
            &mut pda_data,
            &system_key,
            false,
            0,
        );
        let mut token_program_lamports = 0;
        let mut token_program_data = [];
        let token_program_info = AccountInfo::new(
            &token_program_key,
            false,
            false,
            &mut token_program_lamports,
            &mut token_program_data,
            &system_key,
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
        let invalid_receiver_key = Pubkey::new_unique();
        let mut receiver_lamports = 0;
        let mut receiver_data = [];
        let receiver_info = AccountInfo::new(
            &invalid_receiver_key,
            false,
            false,
            &mut receiver_lamports,
            &mut receiver_data,
            &system_key,
            false,
            0,
        );

        let result = process(
            &program_id,
            &[
                transactor_info,
                game_info.clone(),
                players_reg_info,
                stake_info,
                pda_info,
                token_program_info,
                system_info,
                receiver_info,
            ],
            RejectDepositsParams {
                reject_deposits: vec![1],
            },
        );

        let expected: ProgramError = ProcessError::InvalidReceiverAddress.into();
        assert_eq!(result.unwrap_err(), expected);
        let stored = GameState::try_from_slice(&game_info.try_borrow_data().unwrap()).unwrap();
        assert_eq!(stored.deposits[0].status, DepositStatus::Pending);
    }
}
