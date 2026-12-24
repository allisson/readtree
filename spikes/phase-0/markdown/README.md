<h1 align="center">Hostile &amp; <em>odd</em> Markdown</h1>
<p align="center"><img src="img/ok.png" width="80" alt="local ok"> <a href="https://example.com/x"><img src="https://example.com/badge.svg" alt="badge"></a></p>

[javascript](javascript:alert(1)) · [file](file:///etc/passwd) · [data](data:text/html,x) · [custom](vscode://open) · [web](https://example.com/a) · [mail](mailto:a@example.com) · [relative](docs/other.md#part) · [outside](../../../secret.md) · [anchor](#last-section) · <a href="javascript:alert(2)">rawjs</a> · [upper](JaVaScRiPt:alert(3)) · <https://example.com/auto> · [lie](https://evil.example "https://good.example")

## Images

Local: ![ok](img/ok.png) Outside: ![outside](../outside.png) Absolute: ![absolute](/etc/passwd) File: ![file](file:///etc/passwd) Remote: ![remote](https://example.com/a/very/long/path/picture.png?token=1) Protocol-relative: ![slashes](//example.com/p.png) Data: ![data](data:image/png;base64,iVBORw0KGgo=) Missing: ![missing](img/none.png)

SVG that points outside: ![svg](img/outside.svg)

<picture><source media="(prefers-color-scheme: dark)" srcset="https://example.com/dark.png"><img src="img/ok.png" width="40" alt="picture"></picture>

## Embedded HTML

<script>alert("SCRIPT SHOWN")</script>
<style>body { background: url(https://example.com/css.png) } /* STYLE SHOWN */</style>
<iframe src="https://example.com/frame"></iframe>
<div onclick="alert(4)" style="background-image: url(https://example.com/bg.png)">A div with `onclick` and **bold** inside</div>
<video src="https://example.com/v.mp4" poster="https://example.com/poster.png"></video>
<form action="https://example.com"><input value="INPUT"><button>Send</button></form>

<details><summary>Closed details</summary>

Hidden **until** opened.

</details>

Press <kbd>Ctrl</kbd>+<kbd>C</kbd>, H<sub>2</sub>O, x<sup>2</sup>, line<br>break, <mark>mark</mark>.

## GitHub features

- [x] Done
- [ ] Open
  1. Nested one
  2. Nested two

| Left | Center | Right |
| :--- | :---: | ---: |
| `a \| b` | **bold** | 1 |
| A longer cell with a [link](https://example.com/cell) | ~~gone~~ | 1,000 |

> [!WARNING]
> An alert from GitHub.

A footnote[^1], an emoji shortcode :rocket: and a real one 🚀, 日本語, العربية, $x^2$.

```rust
fn main() { println!("hi"); } // a comment
```

```mermaid
graph TD; A-->B;
```

    indented code

[^1]: The footnote.

## Last section

The end.
