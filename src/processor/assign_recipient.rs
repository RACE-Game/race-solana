use borsh::BorshDeserialize;
use solana_program::{account_info::{AccountInfo, next_account_info}, entrypoint::ProgramResult, pubkey::Pubkey, program_error::ProgramError};

use crate::{
    error::ProcessError,
    state::{RecipientSlotOwner, RecipientState},
    types::AssignRecipientParams,
};

use super::misc::pack_state_to_account;

#[inline(never)]
pub fn process(
    _program_id: &Pubkey,
    accounts: &[AccountInfo],
    params: AssignRecipientParams,
) -> ProgramResult {

    let AssignRecipientParams { identifier } = params;

    let accounts_iter = &mut accounts.iter();

    let payer = next_account_info(accounts_iter)?;
    let recipient_account = next_account_info(accounts_iter)?;
    let assign_account = next_account_info(accounts_iter)?;
    let system_program = next_account_info(accounts_iter)?;

    if !payer.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }

    let mut recipient_state = RecipientState::try_from_slice(&recipient_account.try_borrow_data()?)?;

    if !recipient_state.is_initialized {
        return Err(ProcessError::InvalidRecipientAddress)?;
    }

    match recipient_state.cap_addr {
        Some(cap_addr) if cap_addr.eq(payer.key) => {}
        _ => return Err(ProcessError::NoRecipientUpdateCap)?,
    }

    for slot in recipient_state.slots.iter_mut() {
        for share in slot.shares.iter_mut() {
            match &share.owner {
                RecipientSlotOwner::Unassigned { identifier: target_identifier } => {
                    if target_identifier.eq(&identifier) {
                        share.owner = RecipientSlotOwner::Assigned {
                            addr: assign_account.key.clone(),
                        }
                    }
                }
                _ => (),
            }
        }
    }

    pack_state_to_account(&recipient_state, &recipient_account, &payer, &system_program)?;

    Ok(())
}
