fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().is_some_and(|x| x == "--help") {
        println!("Exemple : rquicklook README.md");
        return;
    }
    match rquicklook::run(&a) {
        Ok(s) => println!("{s}"),
        Err(e) => {
            eprintln!("{e} | rquicklook --help");
            std::process::exit(2)
        }
    }
}
