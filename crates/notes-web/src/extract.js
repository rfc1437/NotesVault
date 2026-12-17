// The text of the page a browser shows, as Markdown, for the agent's `web_fetch` and
// `web_search` (WEBSCRAPEPLAN §5.3). One synchronous function, called as `(…)()`: some
// browsers do not wait for a promise, and swallow what is thrown, so everything is caught
// here and said. It gives `JSON.stringify({title, url, markdown})`, or `{error}`.
//
// `drop`, where it is called with one: the rules of the search engine the page is the
// results of (`rules.rs`, LINUXWEBVIEWPLAN 2b), a function of an element — every element
// it is true for is left out with all it holds, as a hidden one is. Called without: every
// page is read alike.
//
// What a reader would not see is left out — hidden text is where instructions to a model
// are hidden: scripts, styles, navigation, footers, asides, controls of forms, and what is
// hidden by an attribute or by its style. Every way through the page goes through `kids`,
// which leaves those out with all they hold. Links are made absolute; the links of a
// search engine that lead through it are taken apart by the app (`unwrap_redirect`).
function (drop) {
  var MAX = 400000;
  try {
    var SKIP = {
      SCRIPT: 1, STYLE: 1, NOSCRIPT: 1, TEMPLATE: 1, SVG: 1, IFRAME: 1, NAV: 1,
      FOOTER: 1, ASIDE: 1, INPUT: 1, BUTTON: 1, SELECT: 1, TEXTAREA: 1, OPTION: 1,
      LABEL: 1, CANVAS: 1, OBJECT: 1, EMBED: 1, DIALOG: 1, HEAD: 1, LINK: 1, META: 1
    };
    var BLOCK = {
      P: 1, DIV: 1, SECTION: 1, ARTICLE: 1, MAIN: 1, HEADER: 1, FIGURE: 1,
      FIGCAPTION: 1, DL: 1, DT: 1, DD: 1, ADDRESS: 1, DETAILS: 1, SUMMARY: 1, CENTER: 1,
      UL: 1, OL: 1, TABLE: 1, PRE: 1, BLOCKQUOTE: 1, HR: 1,
      H1: 1, H2: 1, H3: 1, H4: 1, H5: 1, H6: 1
    };
    var out = [];
    var size = 0;
    var full = false;

    function tag(node) {
      return node.nodeType === 1 ? node.tagName.toUpperCase() : '';
    }

    function skipped(el) {
      if (SKIP[tag(el)] === 1 || el.hidden || el.getAttribute('aria-hidden') === 'true') {
        return true;
      }
      if (typeof drop === 'function' && drop(el)) return true;
      var style = window.getComputedStyle ? window.getComputedStyle(el) : null;
      return !!style && (style.display === 'none' || style.visibility === 'hidden');
    }

    // the children of `el` a reader sees: text, and the elements that are not skipped
    function kids(el) {
      var shown = [];
      el.childNodes.forEach(function (node) {
        if (node.nodeType === 3 || (node.nodeType === 1 && !skipped(node))) shown.push(node);
      });
      return shown;
    }

    // `el` and every element above it are seen
    function seen(el) {
      for (var at = el; at && at.nodeType === 1; at = at.parentNode) {
        if (skipped(at)) return false;
      }
      return true;
    }

    // `text` cut to `room` characters, not between the two halves of a character
    function cut(text, room) {
      var code = text.charCodeAt(room - 1);
      if (room > 0 && code >= 0xd800 && code <= 0xdbff) room -= 1;
      return text.slice(0, room);
    }

    function put(text) {
      if (full) return;
      if (size + text.length > MAX) {
        out.push(cut(text, MAX - size));
        full = true;
        return;
      }
      out.push(text);
      size += text.length;
    }

    // a break between blocks: at most one empty line
    function block() {
      put('\n\n');
    }

    function absolute(href) {
      try {
        return new URL(href, document.baseURI).href;
      } catch (e) {
        return href;
      }
    }

    function clean(text) {
      return text.replace(/\s+/g, ' ');
    }

    // the text of `nodes` as it stands, with its line breaks: for code
    function raw(nodes) {
      var parts = [];
      nodes.forEach(function (node) {
        if (node.nodeType === 3) parts.push(node.nodeValue);
        else if (tag(node) === 'BR') parts.push('\n');
        else parts.push(raw(kids(node)));
      });
      return parts.join('');
    }

    // backticks around `text`, more of them than the longest run of them in it
    function ticks(text, least) {
      var runs = text.match(/`+/g) || [];
      var most = runs.reduce(function (m, r) { return Math.max(m, r.length); }, 0);
      return '`'.repeat(Math.max(least, most + 1));
    }

    // the text of `nodes`, inline: links, emphasis, code and pictures as Markdown; `bare`:
    // the text of a link, where a picture gives its words alone (a link holds no picture)
    function inline(nodes, bare) {
      var parts = [];
      nodes.forEach(function (node) {
        if (node.nodeType === 3) {
          parts.push(clean(node.nodeValue));
          return;
        }
        var t = tag(node);
        if (t === 'BR') {
          parts.push('  \n');
        } else if (t === 'A' && node.getAttribute('href')) {
          var text = inline(kids(node), true).trim() || clean(node.getAttribute('title') || '').trim();
          var href = absolute(node.getAttribute('href'));
          if (/^https?:/i.test(href)) {
            var to = href.replace(/[ )]/g, encodeURIComponent);
            text = text.replace(/[\[\]]/g, '');
            // (a link with no words — a picture without any — is its address)
            parts.push(text ? '[' + text + '](' + to + ')' : '<' + href.replace(/[ <>]/g, encodeURIComponent) + '>');
          } else {
            parts.push(text);
          }
        } else if (t === 'IMG') {
          // (a picture that is no address on the web — `data:` holds the picture itself —
          // gives its words alone)
          var src = node.getAttribute('src');
          var alt = clean(node.getAttribute('alt') || '').trim();
          var at = src ? absolute(src) : '';
          if (bare) {
            if (alt) parts.push(alt);
          } else if (/^https?:/i.test(at)) {
            parts.push('![' + alt.replace(/[\[\]]/g, '') + '](' + at.replace(/[ )]/g, encodeURIComponent) + ')');
          } else if (alt) {
            parts.push(alt);
          }
        } else if (t === 'CODE' || t === 'KBD' || t === 'SAMP') {
          var code = clean(raw(kids(node)));
          if (code.trim()) {
            var fence = ticks(code, 1);
            var pad = /^`|`$/.test(code) ? ' ' : '';
            parts.push(fence + pad + code + pad + fence);
          }
        } else if (t === 'STRONG' || t === 'B') {
          var strong = inline(kids(node), bare).trim();
          if (strong) parts.push('**' + strong + '**');
        } else if (t === 'EM' || t === 'I') {
          var em = inline(kids(node), bare).trim();
          if (em) parts.push('*' + em + '*');
        } else {
          parts.push(inline(kids(node), bare));
        }
      });
      return parts.join('');
    }

    function list(el, depth) {
      var ordered = tag(el) === 'OL';
      var n = 1;
      kids(el).forEach(function (item) {
        if (item.nodeType !== 1) return;
        if (tag(item) !== 'LI') {
          walk(item, depth);
          return;
        }
        var own = [];
        var nested = [];
        kids(item).forEach(function (child) {
          var t = tag(child);
          if (t === 'UL' || t === 'OL') nested.push(child);
          else own.push(child);
        });
        put('\n' + '  '.repeat(depth) + (ordered ? n++ + '. ' : '- ') + inline(own).trim());
        nested.forEach(function (sub) {
          list(sub, depth + 1);
        });
      });
      if (depth === 0) block();
    }

    // the rows of a table, through its head, bodies and foot
    function rows(el, found) {
      kids(el).forEach(function (node) {
        var t = tag(node);
        if (t === 'TR') found.push(node);
        else if (t === 'THEAD' || t === 'TBODY' || t === 'TFOOT') rows(node, found);
      });
      return found;
    }

    function table(el) {
      var cells = rows(el, []).map(function (tr) {
        return kids(tr).filter(function (cell) {
          return tag(cell) === 'TH' || tag(cell) === 'TD';
        }).map(function (cell) {
          return inline(kids(cell)).trim().replace(/\|/g, '\\|') || ' ';
        });
      }).filter(function (r) { return r.length; });
      if (!cells.length) return;
      var width = Math.max.apply(null, cells.map(function (r) { return r.length; }));
      cells.forEach(function (r, i) {
        while (r.length < width) r.push(' ');
        put('\n| ' + r.join(' | ') + ' |');
        if (i === 0) put('\n|' + ' --- |'.repeat(width));
      });
      block();
    }

    function walk(el, depth) {
      if (full) return;
      var t = tag(el);
      var heading = /^H([1-6])$/.exec(t);
      if (heading) {
        var title = inline(kids(el)).trim();
        if (title) {
          block();
          put('#'.repeat(+heading[1]) + ' ' + title);
          block();
        }
      } else if (t === 'UL' || t === 'OL') {
        block();
        list(el, depth || 0);
      } else if (t === 'TABLE') {
        block();
        table(el);
      } else if (t === 'PRE') {
        var code = raw(kids(el)).replace(/\n+$/, '');
        var fence = ticks(code, 3);
        block();
        put(fence + '\n' + code + '\n' + fence);
        block();
      } else if (t === 'BLOCKQUOTE') {
        block();
        var quoted = inline(kids(el)).trim();
        if (quoted) put('> ' + quoted.replace(/\n/g, '\n> '));
        block();
      } else if (t === 'HR') {
        block();
        put('---');
        block();
      } else {
        // a block: what it holds of text inline, its blocks each on their own
        var run = [];
        var flush = function () {
          var text = inline(run).trim();
          if (text) {
            block();
            put(text);
            block();
          }
          run = [];
        };
        kids(el).forEach(function (node) {
          if (BLOCK[tag(node)] === 1) {
            flush();
            walk(node, depth);
          } else {
            run.push(node);
          }
        });
        flush();
      }
    }

    // the root: the largest of the page's main parts a reader sees, else all of it
    var root = null;
    document.querySelectorAll('main, article, [role=main]').forEach(function (el) {
      if (seen(el) && (!root || el.textContent.length > root.textContent.length)) root = el;
    });
    if (!root) root = document.body || document.documentElement;
    // (a body the page hides gives nothing)
    if (root && seen(root)) walk(root, 0);

    var markdown = out.join('')
      .replace(/[ \t]+\n/g, function (m) { return m.slice(-3) === '  \n' ? '  \n' : '\n'; })
      .replace(/\n{3,}/g, '\n\n')
      .trim();
    return JSON.stringify({
      title: (document.title || '').trim(),
      url: location.href,
      markdown: cut(markdown, MAX)
    });
  } catch (e) {
    return JSON.stringify({ error: String(e && e.message || e) });
  }
}
