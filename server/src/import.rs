//! `kmerhosting-forum import-sqlite <export>`: brings the previous forum's topics.

use crate::error::Error;

pub async fn run(_arguments: &[String]) -> Result<(), Error> {
    Err(Error::Config("not written yet".into()))
}
