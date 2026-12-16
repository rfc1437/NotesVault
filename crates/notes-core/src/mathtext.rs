//! Turns simple LaTeX math into readable Unicode text (Greek letters, operators,
//! super/subscripts, fractions, roots).
// ponytail: a symbol translator, not a TeX layout engine; matrices and stacked layouts stay linear.

const SYMBOLS: &[(&str, &str)] = &[
    ("alpha", "α"),
    ("beta", "β"),
    ("gamma", "γ"),
    ("delta", "δ"),
    ("epsilon", "ε"),
    ("varepsilon", "ε"),
    ("zeta", "ζ"),
    ("eta", "η"),
    ("theta", "θ"),
    ("vartheta", "ϑ"),
    ("iota", "ι"),
    ("kappa", "κ"),
    ("lambda", "λ"),
    ("mu", "μ"),
    ("nu", "ν"),
    ("xi", "ξ"),
    ("pi", "π"),
    ("rho", "ρ"),
    ("sigma", "σ"),
    ("tau", "τ"),
    ("upsilon", "υ"),
    ("phi", "φ"),
    ("varphi", "φ"),
    ("chi", "χ"),
    ("psi", "ψ"),
    ("omega", "ω"),
    ("Gamma", "Γ"),
    ("Delta", "Δ"),
    ("Theta", "Θ"),
    ("Lambda", "Λ"),
    ("Xi", "Ξ"),
    ("Pi", "Π"),
    ("Sigma", "Σ"),
    ("Phi", "Φ"),
    ("Psi", "Ψ"),
    ("Omega", "Ω"),
    ("sum", "∑"),
    ("prod", "∏"),
    ("int", "∫"),
    ("iint", "∬"),
    ("oint", "∮"),
    ("infty", "∞"),
    ("partial", "∂"),
    ("nabla", "∇"),
    ("pm", "±"),
    ("mp", "∓"),
    ("times", "×"),
    ("div", "÷"),
    ("cdot", "·"),
    ("cdots", "⋯"),
    ("ldots", "…"),
    ("dots", "…"),
    ("leq", "≤"),
    ("le", "≤"),
    ("geq", "≥"),
    ("ge", "≥"),
    ("neq", "≠"),
    ("ne", "≠"),
    ("approx", "≈"),
    ("equiv", "≡"),
    ("sim", "∼"),
    ("propto", "∝"),
    ("to", "→"),
    ("rightarrow", "→"),
    ("leftarrow", "←"),
    ("Rightarrow", "⇒"),
    ("Leftarrow", "⇐"),
    ("leftrightarrow", "↔"),
    ("Leftrightarrow", "⇔"),
    ("mapsto", "↦"),
    ("in", "∈"),
    ("notin", "∉"),
    ("subset", "⊂"),
    ("subseteq", "⊆"),
    ("supset", "⊃"),
    ("cup", "∪"),
    ("cap", "∩"),
    ("emptyset", "∅"),
    ("varnothing", "∅"),
    ("forall", "∀"),
    ("exists", "∃"),
    ("neg", "¬"),
    ("land", "∧"),
    ("lor", "∨"),
    ("wedge", "∧"),
    ("vee", "∨"),
    ("circ", "∘"),
    ("degree", "°"),
    ("mathbb{R}", "ℝ"),
    ("mathbb{N}", "ℕ"),
    ("mathbb{Z}", "ℤ"),
    ("mathbb{Q}", "ℚ"),
    ("mathbb{C}", "ℂ"),
    ("langle", "⟨"),
    ("rangle", "⟩"),
    ("quad", "  "),
    ("qquad", "    "),
    (",", " "),
    (";", " "),
    ("!", ""),
    (" ", " "),
    ("{", "{"),
    ("}", "}"),
    ("%", "%"),
    ("$", "$"),
    ("&", "&"),
];

fn sup(c: char) -> Option<char> {
    Some(match c {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4' => '⁴',
        '5' => '⁵',
        '6' => '⁶',
        '7' => '⁷',
        '8' => '⁸',
        '9' => '⁹',
        '+' => '⁺',
        '-' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        'n' => 'ⁿ',
        'i' => 'ⁱ',
        'x' => 'ˣ',
        'y' => 'ʸ',
        'a' => 'ᵃ',
        'b' => 'ᵇ',
        'c' => 'ᶜ',
        'd' => 'ᵈ',
        'e' => 'ᵉ',
        'k' => 'ᵏ',
        'm' => 'ᵐ',
        't' => 'ᵗ',
        'T' => 'ᵀ',
        '*' => '*',
        '\'' => '′',
        _ => return None,
    })
}

fn sub(c: char) -> Option<char> {
    Some(match c {
        '0' => '₀',
        '1' => '₁',
        '2' => '₂',
        '3' => '₃',
        '4' => '₄',
        '5' => '₅',
        '6' => '₆',
        '7' => '₇',
        '8' => '₈',
        '9' => '₉',
        '+' => '₊',
        '-' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'a' => 'ₐ',
        'e' => 'ₑ',
        'i' => 'ᵢ',
        'j' => 'ⱼ',
        'k' => 'ₖ',
        'n' => 'ₙ',
        'm' => 'ₘ',
        'o' => 'ₒ',
        'x' => 'ₓ',
        't' => 'ₜ',
        'r' => 'ᵣ',
        's' => 'ₛ',
        'p' => 'ₚ',
        _ => return None,
    })
}

/// The `{...}` group starting at `i` (or a single char), and the index after it.
fn group(c: &[char], i: usize) -> (String, usize) {
    if i >= c.len() {
        return (String::new(), i);
    }
    if c[i] == '{' {
        let mut depth = 0;
        let mut j = i;
        while j < c.len() {
            if c[j] == '{' {
                depth += 1;
            } else if c[j] == '}' {
                depth -= 1;
                if depth == 0 {
                    return (c[i + 1..j].iter().collect(), j + 1);
                }
            }
            j += 1;
        }
        (c[i + 1..].iter().collect(), c.len())
    } else if c[i] == '\\' {
        let mut j = i + 1;
        while j < c.len() && c[j].is_alphabetic() {
            j += 1;
        }
        (
            c[i..j.max(i + 2).min(c.len())].iter().collect(),
            j.max(i + 2).min(c.len()),
        )
    } else {
        (c[i].to_string(), i + 1)
    }
}

/// LaTeX -> Unicode text.
pub fn to_text(src: &str) -> String {
    let c: Vec<char> = src.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '\\' => {
                let mut j = i + 1;
                while j < c.len() && c[j].is_alphabetic() {
                    j += 1;
                }
                if j == i + 1 && j < c.len() {
                    j += 1; // \, \; \{ ...
                }
                let name: String = c[i + 1..j].iter().collect();
                match name.as_str() {
                    "frac" | "dfrac" | "tfrac" => {
                        let (a, k) = group(&c, j);
                        let (b, k2) = group(&c, k);
                        let (a, b) = (to_text(&a), to_text(&b));
                        let wrap = |s: String| {
                            if s.chars().count() > 1 {
                                format!("({s})")
                            } else {
                                s
                            }
                        };
                        out.push_str(&format!("{}⁄{}", wrap(a), wrap(b)));
                        i = k2;
                        continue;
                    }
                    "sqrt" => {
                        let (a, k) = group(&c, j);
                        let a = to_text(&a);
                        out.push_str(&if a.chars().count() > 1 {
                            format!("√({a})")
                        } else {
                            format!("√{a}")
                        });
                        i = k;
                        continue;
                    }
                    "text" | "mathrm" | "mathbf" | "mathit" | "textbf" | "operatorname"
                    | "mathsf" => {
                        let (a, k) = group(&c, j);
                        out.push_str(&if name == "text" { a } else { to_text(&a) });
                        i = k;
                        continue;
                    }
                    "mathbb" => {
                        let (a, k) = group(&c, j);
                        let key = format!("mathbb{{{a}}}");
                        out.push_str(
                            SYMBOLS
                                .iter()
                                .find(|(n, _)| *n == key)
                                .map_or(a.as_str(), |(_, s)| s),
                        );
                        i = k;
                        continue;
                    }
                    "left" | "right" | "big" | "Big" | "displaystyle" | "limits" => {}
                    "sin" | "cos" | "tan" | "log" | "ln" | "exp" | "lim" | "max" | "min"
                    | "det" => out.push_str(&name),
                    _ => match SYMBOLS.iter().find(|(n, _)| *n == name) {
                        Some((_, s)) => out.push_str(s),
                        None => out.push_str(&name),
                    },
                }
                i = j;
            }
            '^' | '_' => {
                let (g, k) = group(&c, i + 1);
                let g = to_text(&g);
                let conv: Option<String> = g
                    .chars()
                    .map(|ch| if c[i] == '^' { sup(ch) } else { sub(ch) })
                    .collect();
                match conv {
                    Some(s) => out.push_str(&s),
                    None if g.chars().count() == 1 => {
                        out.push_str(&format!("{}{g}", if c[i] == '^' { "^" } else { "_" }))
                    }
                    None => out.push_str(&format!("{}({g})", if c[i] == '^' { "^" } else { "_" })),
                }
                i = k;
            }
            '{' | '}' => i += 1,
            ch => {
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn latex() {
        assert_eq!(super::to_text("x^2 + y_1"), "x² + y₁");
        assert_eq!(super::to_text("\\frac{a}{b} \\leq \\pi"), "a⁄b ≤ π");
        assert_eq!(super::to_text("\\sqrt{2}"), "√2");
        assert_eq!(super::to_text("\\sum_{i=1}^{n} i"), "∑ᵢ₌₁ⁿ i");
    }
}
