// DuckDuckGo: what of its page of results is left out (`rules.rs`). Called by the script
// that reads a page (`extract.js`) for every element it would read: true leaves the element
// out with all it holds.
//
// Its ads: a block of results it marks as one (`result--ad`), a block of results with a
// link through the address of its ads (`/y.js` at `duckduckgo.com`, also where its
// redirect `/l/?uddg=…` leads), and such a link wherever it is — so that no title or text of an ad is
// left either.
function (el) {
  // (an address through the ads: at DuckDuckGo or below it, its path `/y.js` — also as
  // the address its redirect `/l/?uddg=…` leads to)
  function through(url) {
    var host = url.hostname.toLowerCase().replace(/\.$/, '');
    var ours = host === 'duckduckgo.com' || /\.duckduckgo\.com$/.test(host);
    return ours && url.pathname === '/y.js';
  }
  function ad(href) {
    try {
      var url = new URL(href || '', document.baseURI);
      if (through(url)) return true;
      var host = url.hostname.toLowerCase().replace(/\.$/, '');
      var redirect = (host === 'duckduckgo.com' || /\.duckduckgo\.com$/.test(host)) &&
        url.pathname === '/l/' && url.searchParams.get('uddg');
      return !!redirect && through(new URL(redirect));
    } catch (e) {
      // (what is no address leads nowhere through the ads)
      return false;
    }
  }
  var cls = el.classList;
  if (!cls) return false;
  if (cls.contains('result--ad')) return true;
  if (el.tagName.toUpperCase() === 'A') return ad(el.getAttribute('href'));
  if (cls.contains('result')) {
    var links = el.querySelectorAll('a[href]');
    for (var i = 0; i < links.length; i++) {
      if (ad(links[i].getAttribute('href'))) return true;
    }
  }
  return false;
}
