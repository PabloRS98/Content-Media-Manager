use pulldown_cmark::{html, Options, Parser};

/// Renderiza Markdown a HTML sanitizado seguro contra XSS.
pub fn render_markdown_safe(input: &str) -> String {
    if input.trim().is_empty() {
        return String::new();
    }
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_TASKLISTS);
    let parser = Parser::new_ext(input, opts);
    let mut raw_html = String::with_capacity(input.len() + 32);
    html::push_html(&mut raw_html, parser);
    ammonia::clean(&raw_html)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_strips_scripts_and_keeps_formatting() {
        let out = render_markdown_safe("**Hola** <script>alert(1)</script> *mundo*");
        assert!(out.contains("<strong>Hola</strong>"));
        assert!(out.contains("<em>mundo</em>"));
        assert!(!out.contains("<script>"));
    }
}
