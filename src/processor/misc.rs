#![allow(dead_code)]
use std::str::FromStr;

use borsh::BorshSerialize;
use solana_program::{
    account_info::AccountInfo,
    entrypoint::ProgramResult,
    msg,
    program::{invoke, invoke_signed},
    program_error::ProgramError,
    program_pack::Pack,
    pubkey::Pubkey,
    rent::Rent,
    system_instruction,
    sysvar::Sysvar,
};

use spl_associated_token_account::get_associated_token_address;
use spl_token::{instruction::transfer, state::Account};

use crate::{error::ProcessError, state::RecipientState};

const NATIVE_MINT: &str = "So11111111111111111111111111111111111111112";

pub fn is_native_mint(mint: &Pubkey) -> bool {
    mint.eq(&Pubkey::from_str(NATIVE_MINT).unwrap())
}

pub fn validate_token_program(token_program: &AccountInfo<'_>) -> ProgramResult {
    if !spl_token::check_id(token_program.key) {
        return Err(ProgramError::IncorrectProgramId);
    }
    Ok(())
}

pub fn validate_token_account_owner(account: &AccountInfo<'_>) -> ProgramResult {
    if account.owner.ne(&spl_token::id()) {
        return Err(ProgramError::InvalidAccountOwner);
    }
    Ok(())
}

pub fn validate_recipient_cap(recipient: &RecipientState, signer: &Pubkey) -> ProgramResult {
    match recipient.cap_addr {
        Some(cap_addr) if cap_addr.eq(signer) => Ok(()),
        _ => Err(ProcessError::NoRecipientUpdateCap.into()),
    }
}

/// Validate if the receiver is owned by account.
/// For SPL token, the receiver must be an ATA of account for mint.
/// For SOL, the receiver must be account.
#[inline(never)]
pub fn validate_receiver(
    account_key: &Pubkey,
    mint: &Pubkey,
    receiver_key: &Pubkey,
) -> ProgramResult {
    if is_native_mint(mint) {
        if receiver_key.ne(&account_key) {
            msg!(
                "Invalid receiver, expected: {:?}, actual: {:?}",
                account_key,
                receiver_key
            );
	    return Err(ProcessError::InvalidReceiverAddress)?;
        }
    } else {
        let ata = get_associated_token_address(account_key, mint);
        if receiver_key.ne(&ata) {
            msg!(
                "Invalid receiver, expected: {:?}, actual: {:?}",
                ata,
                receiver_key
            );
            return Err(ProcessError::InvalidReceiverAddress)?;
        }
    }
    Ok(())
}

#[inline(never)]
pub fn transfer_spl<'a>(
    source_account: AccountInfo<'a>,
    dest_account: AccountInfo<'a>,
    pda: AccountInfo<'a>,
    token_program: &AccountInfo<'a>,
    amount: Option<u64>,
    signer_seeds: &[&[&[u8]]],
) -> ProgramResult {
    validate_token_program(token_program)?;
    validate_token_account_owner(&source_account)?;
    validate_token_account_owner(&dest_account)?;

    if Account::unpack(&dest_account.try_borrow_data()?).is_err() {
        return Err(ProcessError::ReceiverUninitialized)?;
    }

    let amount = match amount {
        Some(amount) => amount,
        None => Account::unpack(&source_account.try_borrow_data()?)?.amount,
    };

    let ix = transfer(
        token_program.key,
        source_account.key,
        dest_account.key,
        &pda.key,
        &[pda.key],
        amount,
    )?;

    msg!("Transfer {} SPL to {}", amount, dest_account.key);

    invoke_signed(
        &ix,
        &[source_account.clone(), dest_account.clone(), pda.clone()],
        signer_seeds,
    )?;

    Ok(())
}

#[inline(never)]
pub fn transfer_sol<'a>(
    source_account: AccountInfo<'a>,
    dest_account: AccountInfo<'a>,
    amount: Option<u64>,
    signer_seeds: &[&[&[u8]]],
) -> ProgramResult {
    let amount = amount.unwrap_or_else(|| source_account.lamports());
    let ix =
        solana_program::system_instruction::transfer(source_account.key, dest_account.key, amount);

    msg!("Transfer {} Lamports to {}", amount, dest_account.key);

    invoke_signed(
        &ix,
        &[source_account.clone(), dest_account.clone()],
        signer_seeds,
    )?;

    Ok(())
}

#[inline(never)]
pub fn general_transfer<'a>(
    source_account: &AccountInfo<'a>,
    dest_account: &AccountInfo<'a>,
    mint: &Pubkey,
    amount: Option<u64>,
    pda: &AccountInfo<'a>,
    signer_seeds: &[&[&[u8]]],
    token_program: &AccountInfo<'a>,
) -> ProgramResult {
    if is_native_mint(mint) {
        transfer_sol(
            source_account.to_owned(),
            dest_account.to_owned(),
            amount,
            signer_seeds,
        )?;
    } else {
        transfer_spl(
            source_account.to_owned(),
            dest_account.to_owned(),
            pda.to_owned(),
            token_program,
            amount,
            signer_seeds,
        )?;
    }
    Ok(())
}

#[inline(never)]
pub fn append_state_to_account<'a, T: BorshSerialize>(
    state: &T,
    account: &AccountInfo<'a>,
    payer: &AccountInfo<'a>,
    system_program: &AccountInfo<'a>,
) -> ProgramResult {
    let old_len = account.data_len();
    let new_data_len = borsh::object_length(&state)?;
    account.realloc(account.data_len() + new_data_len, false)?;
    let rent = Rent::get()?;
    let new_minimum_balance = rent.minimum_balance(old_len + new_data_len);
    let lamports_diff = new_minimum_balance.saturating_sub(account.lamports());

    msg!(
        "Transfer {} lamports to make account rent-exempt({}).",
        lamports_diff,
        new_minimum_balance
    );
    if lamports_diff > 0 {
        invoke(
            &system_instruction::transfer(payer.key, account.key, lamports_diff),
            &[payer.clone(), account.clone(), system_program.clone()],
        )?;
    }
    borsh::to_writer(&mut account.try_borrow_mut_data()?[old_len..], &state)?;
    Ok(())
}

#[inline(never)]
pub fn pack_state_to_account<'a, T: BorshSerialize>(
    state: T,
    account: &AccountInfo<'a>,
    payer: &AccountInfo<'a>,
    system_program: &AccountInfo<'a>,
) -> ProgramResult {
    let new_data_len = borsh::object_length(&state)?;
    let old_data_len = account.data_len();

    msg!("Account data size: {} -> {}", old_data_len, new_data_len);

    if new_data_len != old_data_len {
        msg!("Realloc account data");
        account.realloc(new_data_len, false)?;

        // When the new data is bigger than the old data, we do realloc.
        // And check if more lamports are required for rent-exempt.
        if new_data_len > old_data_len {
            let rent = Rent::get()?;
            let new_minimum_balance = rent.minimum_balance(new_data_len);
            let lamports_diff = new_minimum_balance.saturating_sub(account.lamports());

            msg!(
                "Transfer {} lamports to make account rent-exempt({}).",
                lamports_diff,
                new_minimum_balance
            );
            if lamports_diff > 0 {
                invoke(
                    &system_instruction::transfer(payer.key, account.key, lamports_diff),
                    &[payer.clone(), account.clone(), system_program.clone()],
                )?;
            }
        }
    }
    borsh::to_writer(&mut account.try_borrow_mut_data()?[..], &state)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use solana_program::program_error::ProgramError;

    #[test]
    fn validates_spl_token_program_id() {
        let owner = Pubkey::new_unique();
        let mut lamports = 0;
        let mut data = [];
        let token_program = spl_token::id();
        let valid = AccountInfo::new(
            &token_program,
            false,
            false,
            &mut lamports,
            &mut data,
            &owner,
            true,
            0,
        );
        assert!(validate_token_program(&valid).is_ok());

        let invalid_key = Pubkey::new_unique();
        let invalid = AccountInfo::new(
            &invalid_key,
            false,
            false,
            &mut lamports,
            &mut data,
            &owner,
            true,
            0,
        );
        assert!(matches!(
            validate_token_program(&invalid),
            Err(ProgramError::IncorrectProgramId)
        ));
    }

    #[test]
    fn validates_spl_token_account_owner() {
        let key = Pubkey::new_unique();
        let mut lamports = 0;
        let mut data = [];
        let token_program = spl_token::id();
        let valid = AccountInfo::new(
            &key,
            false,
            false,
            &mut lamports,
            &mut data,
            &token_program,
            false,
            0,
        );
        assert!(validate_token_account_owner(&valid).is_ok());

        let invalid_owner = Pubkey::new_unique();
        let invalid = AccountInfo::new(
            &key,
            false,
            false,
            &mut lamports,
            &mut data,
            &invalid_owner,
            false,
            0,
        );
        assert!(matches!(
            validate_token_account_owner(&invalid),
            Err(ProgramError::InvalidAccountOwner)
        ));
    }

    #[test]
    fn validates_recipient_cap() {
        let cap = Pubkey::new_unique();
        let unauthorized = Pubkey::new_unique();
        let recipient = RecipientState {
            is_initialized: true,
            cap_addr: Some(cap),
            slots: vec![],
        };
        assert!(validate_recipient_cap(&recipient, &cap).is_ok());

        let expected: ProgramError = ProcessError::NoRecipientUpdateCap.into();
        assert_eq!(
            validate_recipient_cap(&recipient, &unauthorized),
            Err(expected)
        );

        let recipient_without_cap = RecipientState {
            is_initialized: true,
            cap_addr: None,
            slots: vec![],
        };
        let expected: ProgramError = ProcessError::NoRecipientUpdateCap.into();
        assert_eq!(
            validate_recipient_cap(&recipient_without_cap, &unauthorized),
            Err(expected)
        );
    }
}
