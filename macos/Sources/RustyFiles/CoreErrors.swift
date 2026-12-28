/// UniFFI's `localizedDescription` is the type's name and fields unless the type describes itself. The description
/// is the Rust error's own text (`uniffi::export(Display)`). A new error enum of the core needs a line here too.
extension ArchiveError: CustomStringConvertible {}
extension FerryError: CustomStringConvertible {}
extension FsError: CustomStringConvertible {}
