fn main() -> platform::R<()> {
    platform::serve(installer::execute)
}
