use crate::{
    error::ProcessError,
    processor::misc::pack_state_to_account,
    state::{GameReg, GameState, GameStatus, RegistryState},
};

use borsh::BorshDeserialize;
use solana_program::{
    account_info::{next_account_info, AccountInfo}, clock::Clock, entrypoint::ProgramResult, msg, program_error::ProgramError, pubkey::Pubkey, sysvar::Sysvar
};


#[inline(never)]
pub fn process(program_id: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    let account_iter = &mut accounts.iter();
    let payer = next_account_info(account_iter)?;
    let registry_account = next_account_info(account_iter)?;
    let game_account = next_account_info(account_iter)?;
    let system_program = next_account_info(account_iter)?;

    msg!("payer pubkey {}", payer.key.clone());
    msg!("reg account {}", registry_account.key.clone());

    if !payer.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }

    if registry_account.owner.ne(program_id) {
        return Err(ProgramError::InvalidAccountOwner);
    }

    let mut registry_state = RegistryState::try_from_slice(&registry_account.try_borrow_data()?)?;
    msg!("owner pubkey {}", registry_state.owner.clone());

    if !registry_state.is_initialized {
        return Err(ProgramError::UninitializedAccount);
    }

    if registry_state.is_private && registry_state.owner.ne(payer.key) {
        return Err(ProcessError::InvalidOwner)?;
    }

    // TODO: Check on transport side?
    if registry_state.games.len() as u16 == registry_state.size {
        return Err(ProcessError::RegistrationIsFull)?;
    }

    if game_account.owner.ne(program_id) {
        return Err(ProgramError::InvalidAccountOwner);
    }

    let game_state = GameState::try_from_slice(&game_account.try_borrow_data()?)?;

    if game_state.game_status.ne(&GameStatus::Initialized) {
        return Err(ProgramError::UninitializedAccount);
    }

    if game_state.owner.ne(payer.key) {
        return Err(ProcessError::InvalidOwner)?;
    }

    if registry_state.size as usize == registry_state.games.len() {
        return Err(ProcessError::RegistrationIsFull)?;
    }

    if registry_state.games.len() > 0 {
        if registry_state
            .games
            .iter()
            .any(|reg| reg.addr.eq(game_account.key))
        {
            return Err(ProcessError::GameAlreadyRegistered)?;
        }
    }

    let clock = Clock::get()?;
    let timestamp = clock.unix_timestamp as u64;
    let reg_game = GameReg {
        title: game_state.title.clone(),
        addr: game_account.key.clone(),
        reg_time: timestamp,
        bundle_key: game_state.bundle_key.clone(),
    };

    registry_state.games.push(reg_game);

    msg!(
        "Registered game {} to {}",
        game_account.key.clone(),
        registry_account.key.clone()
    );

    pack_state_to_account(registry_state, &registry_account, &payer, &system_program)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::RegistryState;
    use solana_program::system_program;

    #[test]
    fn rejects_game_account_not_owned_by_program() {
        let program_id = Pubkey::new_unique();
        let payer_key = Pubkey::new_unique();
        let registry_key = Pubkey::new_unique();
        let game_key = Pubkey::new_unique();
        let attacker_owner = Pubkey::new_unique();
        let system_key = system_program::id();
        let registry_state = RegistryState {
            is_initialized: true,
            is_private: false,
            size: 10,
            owner: payer_key,
            games: Box::new(vec![]),
        };
        let mut registry_data = borsh::to_vec(&registry_state).unwrap();
        let mut payer_lamports = 0;
        let mut payer_data = [];
        let payer_info = AccountInfo::new(
            &payer_key,
            true,
            false,
            &mut payer_lamports,
            &mut payer_data,
            &system_key,
            false,
            0,
        );
        let mut registry_lamports = 0;
        let registry_info = AccountInfo::new(
            &registry_key,
            false,
            true,
            &mut registry_lamports,
            &mut registry_data,
            &program_id,
            false,
            0,
        );
        let mut game_lamports = 0;
        let mut game_data = [];
        let game_info = AccountInfo::new(
            &game_key,
            false,
            false,
            &mut game_lamports,
            &mut game_data,
            &attacker_owner,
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
            &[payer_info, registry_info, game_info, system_info],
        );

        assert_eq!(
            result.unwrap_err(),
            ProgramError::InvalidAccountOwner
        );
    }
}
