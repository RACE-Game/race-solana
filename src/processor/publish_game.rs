use crate::types::PublishParams;
use crate::error::ProcessError;
use solana_program::{
    account_info::AccountInfo,
    entrypoint::ProgramResult,
    pubkey::Pubkey,
};

#[inline(never)]
pub fn process(
    _program_id: &Pubkey,
    _accounts: &[AccountInfo],
    _params: PublishParams,
) -> ProgramResult {
    return Err(ProcessError::InstructionDeprecated)?;
}
