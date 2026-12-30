"use strict";
// Carries out the hiding rules that CSS cannot express, such as "the card
// that contains the word Sponsored". A rule is a list of steps; each step
// turns a set of elements into the next one. Rules come from the app's
// filter lists; the text and elements they look at come from the page.

const MAX_TEXT = 20000;
const MAX_ELEMENTS = 5000;

// "/words/i" is a pattern; anything else is plain text to look for.
function textTest(arg) {
  const pattern = /^\/(.+)\/([imsu]*)$/s.exec(arg);
  if (pattern) {
    const re = new RegExp(pattern[1], pattern[2]);
    return (text) => re.test(text);
  }
  const plain = arg.replace(/^(["'])(.*)\1$/s, "$2");
  return (text) => text.includes(plain);
}

// Like textTest, but plain text must be the whole value.
function valueTest(arg) {
  if (/^\/.+\/[imsu]*$/s.test(arg)) return textTest(arg);
  const plain = arg.replace(/^(["'])(.*)\1$/s, "$2");
  return (value) => value === plain || value === `"${plain}"`;
}

function cssTest(arg, pseudo) {
  const at = arg.indexOf(":");
  if (at < 0) throw new Error("no property");
  const name = arg.slice(0, at).trim();
  const test = valueTest(arg.slice(at + 1).trim());
  return (e) => test(getComputedStyle(e, pseudo).getPropertyValue(name));
}

// `"name"="value"`; either may be a pattern, and the value may be missing.
function attributeTest(arg) {
  const parts = /^("[^"]*"|\/.+?\/[imsu]*|[^=]+?)(?:=(.+))?$/s.exec(arg.trim());
  if (!parts) throw new Error("no attribute");
  const name = valueTest(parts[1].replace(/^"(.*)"$/s, "$1"));
  const value = parts[2] ? valueTest(parts[2].replace(/^"(.*)"$/s, "$1")) : () => true;
  return (e) => [...e.attributes].some((a) => name(a.name) && value(a.value));
}

function selectorStep(selector) {
  const next = selector.trimStart();
  // Elements next to the current one: looked up from their parent.
  if (/^[+~]/.test(next)) {
    return (e) => {
      const parent = e.parentElement;
      if (!parent) return [];
      const at = [...parent.children].indexOf(e) + 1;
      return parent.querySelectorAll(`:scope > :nth-child(${at}) ${next}`);
    };
  }
  if (next !== selector || next.startsWith(">")) {
    return (e) => e.querySelectorAll(`:scope ${next}`);
  }
  // No space before it: one more condition on the element itself.
  return (e) => (e.matches(selector) ? [e] : []);
}

function pathStep(arg) {
  // Lists may quote the whole path.
  const quoted = /^"(.*)"$/s.exec(arg);
  const selector = quoted ? quoted[1].replaceAll('\\"', '"') : arg;
  return (e) => {
    const found = document.evaluate(
      selector, e, null, XPathResult.UNORDERED_NODE_SNAPSHOT_TYPE, null
    );
    const out = [];
    for (let i = 0; i < found.snapshotLength; i++) {
      const node = found.snapshotItem(i);
      if (node.nodeType === Node.ELEMENT_NODE) out.push(node);
    }
    return out;
  };
}

function upwardStep(arg) {
  const levels = Number(arg);
  if (!Number.isInteger(levels)) {
    return (e) => [e.parentElement?.closest(arg)].filter(Boolean);
  }
  return (e) => {
    let at = e;
    for (let i = 0; i < levels && at; i++) at = at.parentElement;
    return at ? [at] : [];
  };
}

const keep = (test) => (e) => (test(e) ? [e] : []);

// One step as a function from an element to the elements that follow.
function compileStep({ type, arg }) {
  switch (type) {
    case "css-selector":
      return selectorStep(arg);
    case "has-text": {
      const test = textTest(arg);
      return keep((e) => test(e.textContent.slice(0, MAX_TEXT)));
    }
    case "min-text-length":
      return keep((e) => e.textContent.length >= Number(arg));
    case "matches-attr":
      return keep(attributeTest(arg));
    case "matches-css":
      return keep(cssTest(arg, null));
    case "matches-css-before":
      return keep(cssTest(arg, "::before"));
    case "matches-css-after":
      return keep(cssTest(arg, "::after"));
    case "matches-path": {
      const test = textTest(arg);
      return keep(() => test(location.pathname + location.search));
    }
    case "upward":
      return upwardStep(arg);
    case "xpath":
      return pathStep(arg);
    default:
      throw new Error("unknown step");
  }
}

// A rule as a function that lists its elements, or null if it cannot run.
function compileRule(rule) {
  try {
    const [first, ...rest] = rule.selector;
    const startsWithSelector = first.type === "css-selector";
    const steps = (startsWithSelector ? rest : rule.selector).map(compileStep);
    return () => {
      let found = startsWithSelector
        ? [...document.querySelectorAll(first.arg)]
        : [document.documentElement];
      for (const step of steps) {
        const next = new Set();
        for (const e of found.slice(0, MAX_ELEMENTS)) {
          for (const n of step(e)) next.add(n);
        }
        found = [...next];
      }
      return found;
    };
  } catch {
    return null;
  }
}

class ProceduralRules {
  constructor(rules) {
    this.rules = [];
    for (const rule of rules) {
      const find = compileRule(rule);
      if (find) this.rules.push({ find, action: rule.action, done: new WeakSet() });
    }
    // Element -> the inline `display` it had before it was hidden.
    this.hidden = new Map();
    this.timer = null;
    this.pause = 200;
  }

  schedule() {
    if (this.rules.length === 0 || this.timer !== null) return;
    this.timer = setTimeout(() => this.run(), this.pause);
  }

  run() {
    this.timer = null;
    const start = performance.now();
    const hide = new Set();
    this.rules = this.rules.filter((rule) => {
      try {
        for (const e of rule.find()) this.apply(rule, e, hide);
        return true;
      } catch {
        return false; // the engine cannot read it, and never will
      }
    });
    this.update(hide);
    // At most a tenth of the page's time, however slow the page is.
    this.pause = Math.min(5000, Math.max(200, (performance.now() - start) * 10));
  }

  apply({ action, done }, e, hide) {
    // Hiding the whole page is never what a rule means.
    const root = e === document.documentElement || e === document.body;
    if (!action) {
      if (!root) hide.add(e);
      return;
    }
    switch (action.type) {
      case "remove":
        if (!root) e.remove();
        break;
      case "remove-attr":
        e.removeAttribute(action.arg);
        break;
      case "remove-class":
        // Removing a missing class still counts as a change to the page,
        // which would run the rules again, forever.
        if (e.classList.contains(action.arg)) e.classList.remove(action.arg);
        break;
      case "style":
        if (!done.has(e)) e.style.cssText += `;${action.arg}`;
        done.add(e);
        break;
    }
  }

  // Feeds reuse their elements: one that no longer matches is shown again.
  update(hide) {
    for (const [e, [value, priority]] of this.hidden) {
      if (hide.has(e)) continue;
      e.style.setProperty("display", value, priority);
      this.hidden.delete(e);
    }
    for (const e of hide) {
      if (!this.hidden.has(e)) {
        this.hidden.set(e, [
          e.style.getPropertyValue("display"),
          e.style.getPropertyPriority("display"),
        ]);
      }
      e.style.setProperty("display", "none", "important");
    }
  }
}

if (typeof module !== "undefined") {
  module.exports = { ProceduralRules, attributeTest, compileRule, textTest, valueTest };
}
