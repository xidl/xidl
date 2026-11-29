use super::Error;
use std::error::Error as StdError;
use std::io;

#[test]
fn io_variant_reports_the_io_error_as_its_source() {
    let error = Error::Io(io::Error::new(io::ErrorKind::NotFound, "missing input"));
    let source = error.source().expect("io error must expose its source");
    assert_eq!(source.to_string(), "missing input");
}
