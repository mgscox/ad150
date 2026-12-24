// Rules that CSS cannot express, such as "the box around any text saying Sponsored".
// A rule is a list of steps, each narrowing or moving the set of elements.
var runProcedural = (() => {
  const pattern = (text) => {
    const regex = /^\/(.+)\/([a-z]*)$/.exec(text);
    if (!regex) return (value) => value.includes(text);
    const test = new RegExp(regex[1], regex[2].replace("g", ""));
    return (value) => test.test(value);
  };

  function select(elements, selector) {
    if (!elements) return [...document.querySelectorAll(selector)];
    // With a leading combinator it moves on from each element; otherwise it tests it.
    const combinator = /^\s*[>+~]|^\s/.exec(selector)?.[0].trim();
    if (combinator === undefined) return elements.filter((element) => element.matches(selector));
    return elements.flatMap((element) => {
      if (combinator !== "+" && combinator !== "~") return [...element.querySelectorAll(`:scope${selector}`)];
      if (!element.parentElement) return [];
      const position = [...element.parentElement.children].indexOf(element) + 1;
      return [...element.parentElement.querySelectorAll(`:scope > :nth-child(${position})${selector}`)];
    });
  }

  function matchesCss(argument, pseudo) {
    const [, property, value] = /^\s*([\w-]+)\s*:\s*(.+?)\s*$/.exec(argument);
    const test = value.startsWith("/") ? pattern(value) : (actual) => actual === value;
    return (element) => test(getComputedStyle(element, pseudo).getPropertyValue(property));
  }

  function matchesAttribute(argument) {
    const unquote = (text) => text.trim().replace(/^"(.*)"$/, "$1");
    const [, name, value] = /^\s*("[^"]*"|\/.+?\/[a-z]*|[^=]+?)\s*(?:=\s*(.*))?$/.exec(argument);
    const nameFits = name.startsWith("/") ? pattern(name) : (actual) => actual === unquote(name);
    const wanted = value === undefined ? null : unquote(value);
    const valueFits = wanted === null ? () => true : wanted.startsWith("/") ? pattern(wanted) : (actual) => actual === wanted;
    return (element) => [...element.attributes].some((attribute) => nameFits(attribute.name) && valueFits(attribute.value));
  }

  function upward(argument) {
    if (!/^\d+$/.test(argument)) return (element) => element.parentElement?.closest(argument);
    return (element) => {
      for (let count = Number(argument); count > 0 && element; count--) element = element.parentElement;
      return element;
    };
  }

  function xpath(elements, expression) {
    return (elements ?? [document]).flatMap((from) => {
      const found = document.evaluate(expression, from, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null);
      return Array.from({ length: found.snapshotLength }, (_, index) => found.snapshotItem(index))
        .filter((node) => node instanceof Element);
    });
  }

  const all = () => [...document.querySelectorAll("*")];
  const steps = {
    "css-selector": (elements, argument) => select(elements, argument),
    "has-text": (elements = all(), argument) => {
      const test = pattern(argument);
      return elements.filter((element) => test(element.textContent));
    },
    "min-text-length": (elements = all(), argument) => elements.filter((element) => element.textContent.length >= Number(argument)),
    "matches-attr": (elements = all(), argument) => elements.filter(matchesAttribute(argument)),
    "matches-css": (elements = all(), argument) => elements.filter(matchesCss(argument, null)),
    "matches-css-before": (elements = all(), argument) => elements.filter(matchesCss(argument, "::before")),
    "matches-css-after": (elements = all(), argument) => elements.filter(matchesCss(argument, "::after")),
    "matches-path": (elements = all(), argument) => (pattern(argument)(location.pathname + location.search) ? elements : []),
    upward: (elements = all(), argument) => elements.map(upward(argument)).filter(Boolean),
    xpath,
  };

  const actions = {
    hide: (element) => element.style.setProperty("display", "none", "important"),
    style: (element, argument) => (element.style.cssText += `;${argument}`),
    remove: (element) => element.remove(),
    "remove-attr": (element, argument) => element.removeAttribute(argument),
    "remove-class": (element, argument) => element.classList.remove(argument),
  };

  return ({ selector, action }) => {
    let elements;
    for (const { type, arg } of selector) {
      if (!steps[type]) return;
      elements = steps[type](elements, arg);
      if (elements.length === 0) return;
    }
    const act = actions[action?.type ?? "hide"];
    if (act) new Set(elements).forEach((element) => act(element, action?.arg));
  };
})();
