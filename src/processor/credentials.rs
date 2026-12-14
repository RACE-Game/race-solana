use solana_program::{entrypoint::ProgramResult, program_error::ProgramError};

use crate::error::ProcessError;

const EC_PUBLIC_DER_LEN: usize = 91;
const RSA_PUBLIC_DER_LEN: usize = 294;
const PUBLIC_CREDENTIALS_LEN: usize = 4 + EC_PUBLIC_DER_LEN + 4 + RSA_PUBLIC_DER_LEN;

pub fn validate_credentials(raw: &[u8]) -> ProgramResult {
    if raw.len() != PUBLIC_CREDENTIALS_LEN {
        return Err(ProcessError::InvalidCredentials.into());
    }

    let ec_len = u32::from_le_bytes(
        raw[0..4]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    ) as usize;
    if ec_len != EC_PUBLIC_DER_LEN {
        return Err(ProcessError::InvalidCredentials.into());
    }

    let rsa_len_offset = 4 + EC_PUBLIC_DER_LEN;
    let rsa_len = u32::from_le_bytes(
        raw[rsa_len_offset..rsa_len_offset + 4]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    ) as usize;
    if rsa_len != RSA_PUBLIC_DER_LEN {
        return Err(ProcessError::InvalidCredentials.into());
    }

    if raw.len() != rsa_len_offset + 4 + rsa_len {
        return Err(ProcessError::InvalidCredentials.into());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn credentials() -> Vec<u8> {
        let mut raw = Vec::with_capacity(PUBLIC_CREDENTIALS_LEN);
        raw.extend_from_slice(&(EC_PUBLIC_DER_LEN as u32).to_le_bytes());
        raw.extend_from_slice(&[1u8; EC_PUBLIC_DER_LEN]);
        raw.extend_from_slice(&(RSA_PUBLIC_DER_LEN as u32).to_le_bytes());
        raw.extend_from_slice(&[2u8; RSA_PUBLIC_DER_LEN]);
        raw
    }

    #[test]
    fn accepts_exact_v3_layout() {
        assert!(validate_credentials(&credentials()).is_ok());
    }

    #[test]
    fn rejects_wrong_lengths_and_trailing_bytes() {
        let mut short = credentials();
        short.pop();
        assert!(validate_credentials(&short).is_err());

        let mut trailing = credentials();
        trailing.push(0);
        assert!(validate_credentials(&trailing).is_err());

        let mut wrong_ec = credentials();
        wrong_ec[0..4].copy_from_slice(&90u32.to_le_bytes());
        assert!(validate_credentials(&wrong_ec).is_err());
    }
}
