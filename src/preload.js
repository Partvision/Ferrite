(() => {
  // Only plain same-site pages, never links that might do something when fetched.
  const risky = /log-?out|log-?off|sign-?out|delete|remove|unsubscribe|cart|checkout|buy|pay|confirm|action/i;
  const seen = new Set();
  let wait;
  addEventListener('pointerover', (event) => {
    const link = event.target.closest && event.target.closest('a[href]');
    clearTimeout(wait);
    if (!link || typeof link.href !== 'string') return;
    wait = setTimeout(() => {
      const net = navigator.connection;
      if (net && (net.saveData || /2g/.test(net.effectiveType || ''))) return;
      let url;
      try { url = new URL(link.href, location.href); } catch { return; }
      const page = url.origin + url.pathname;
      if (url.protocol !== 'https:' || url.origin !== location.origin || url.search) return;
      if (link.hasAttribute('download') || page === location.origin + location.pathname) return;
      if (risky.test(url.pathname) || seen.has(page) || seen.size >= 12) return;
      seen.add(page);
      const hint = document.createElement('link');
      hint.rel = 'prefetch';
      hint.as = 'document';
      hint.href = url.href;
      document.head.append(hint);
    }, 120);
  }, { passive: true, capture: true });
})();
