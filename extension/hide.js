// Hides ad elements. The rules live in the app; this reports what is on the page.
(async () => {
  // Nobody answers once the extension has been reloaded or removed.
  const ask = (question) => chrome.runtime.sendMessage(question).catch(() => null);

  const page = await ask({ ask: "page" });
  if (!page) return;

  const plainCss = ({ selector, action }) =>
    selector.length === 1 && selector[0].type === "css-selector" && action?.type === "style"
      ? `${selector[0].arg}{${action.arg}}` : null;
  const rules = page.procedural.map((rule) => JSON.parse(rule));
  const css = rules.map(plainCss).filter(Boolean);
  if (css.length) ask({ ask: "styles", css: css.join("\n") });
  const procedural = rules.filter((rule) => !plainCss(rule));

  const known = { classes: new Set(), ids: new Set() };
  let found = { classes: [], ids: [] };
  const note = (kind, name) => {
    if (!name || known[kind].has(name)) return;
    known[kind].add(name);
    found[kind].push(name);
  };
  const look = (element) => {
    note("ids", element.id);
    element.classList.forEach((name) => note("classes", name));
  };

  // One question at a time. What turns up meanwhile goes in the next.
  let asking = false;
  async function report() {
    if (asking || !page.generic) return;
    asking = true;
    while (found.classes.length || found.ids.length) {
      const { classes, ids } = found;
      found = { classes: [], ids: [] };
      await ask({ ask: "names", classes, ids, exceptions: page.exceptions });
    }
    asking = false;
  }

  let scheduled = false;
  function update() {
    report();
    if (scheduled || procedural.length === 0) return;
    scheduled = true;
    requestAnimationFrame(() => {
      scheduled = false;
      for (const rule of procedural) {
        try { runProcedural(rule); } catch {} // One bad rule must not stop the rest.
      }
    });
  }

  new MutationObserver((changes) => {
    for (const { type, target, addedNodes } of changes) {
      if (type === "attributes") look(target);
      for (const node of addedNodes) {
        if (!(node instanceof Element)) continue;
        look(node);
        node.querySelectorAll("[id],[class]").forEach(look);
      }
    }
    update();
  }).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ["class", "id"] });
  document.querySelectorAll("[id],[class]").forEach(look);
  update();
})();
