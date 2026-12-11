// skyward stub: ring 0.17 only asks for getrandom when its "dev_urandom_fallback"
// feature is on; the recovery never enables it and never links this crate.
#![no_std]
pub struct Error;
pub fn fill(_dest: &mut [u8]) -> Result<(), Error> { Err(Error) }
pub unsafe fn getrandom(_dest: *mut u8, _len: usize, _flags: u32) -> isize { -1 }
