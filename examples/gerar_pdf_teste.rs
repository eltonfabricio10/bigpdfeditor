fn main() {
    let destino = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "testes/ficha-ficticia.pdf".to_string());
    bigpdfeditor::pdf_teste::criar_ficha(std::path::Path::new(&destino))
        .expect("criar ficha fictícia");
    println!("Ficha fictícia criada em {destino}");
}
