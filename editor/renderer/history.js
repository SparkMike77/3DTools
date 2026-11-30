// Undo / redo as a tree. A command is { label, undo(), redo() }; it is pushed after it has been done.
// Doing something new after going back starts a branch instead of throwing the undone steps away.
// Each step remembers which of its branches was used last; redo and the history strip follow that.
// Only the last LIMIT steps back from the current one are kept: older ones (and the branches
// leaving them) are forgotten, so what only they could bring back can be let go.

export const LIMIT = 100;

class Node {
  constructor(cmd, parent) {
    this.cmd = cmd;
    this.parent = parent;
    this.children = [];
    this.next = null;   // the branch redo follows (the one used last)
    this.depth = parent ? parent.depth + 1 : 0;
  }

  get label() { return this.cmd?.label ?? 'Start'; }

  /** The last step along the branches used last from here. */
  get tip() {
    let n = this;
    while (n.next) n = n.next;
    return n;
  }
}

export class History {
  constructor(onChange) {
    this.onChange = onChange;
    this.reset();
  }

  /** Forget every step (a new or opened project starts here). */
  reset() {
    this.root = new Node(null, null);
    this.at = this.root;
  }

  push(cmd) {
    const node = new Node(cmd, this.at);
    this.at.children.push(node);
    this.at.next = node;
    this.at = node;
    this.trim();
    this.onChange();
  }

  /** Forget the steps more than LIMIT back from the current one: the step LIMIT back becomes the
   * start (it can no longer be undone), and every branch off the steps before it goes. */
  trim() {
    if (this.at.depth - this.root.depth <= LIMIT) return;
    let n = this.at;
    while (n.depth - this.root.depth > this.at.depth - this.root.depth - LIMIT) n = n.parent;
    n.parent = null;
    this.root = n;
  }

  /** Every step that can still be undone or redone (all but the start). */
  *commands() {
    const stack = [...this.root.children];
    while (stack.length) {
      const n = stack.pop();
      yield n.cmd;
      stack.push(...n.children);
    }
  }

  undo() {
    const node = this.at;
    if (!node.parent) return null;
    node.cmd.undo();
    this.at = node.parent;
    this.onChange();
    return node.cmd;
  }

  redo() {
    const node = this.at.next;
    if (!node) return null;
    node.cmd.redo();
    this.at = node;
    this.onChange();
    return node.cmd;
  }

  /** Undo back to where the current step and `target` part ways, then redo along to `target`. */
  jumpTo(target) {
    const notify = this.onChange;
    this.onChange = () => {};
    try {
      const path = [];   // from the fork (exclusive) down to target
      let a = this.at, b = target;
      while (b.depth > a.depth) { path.push(b); b = b.parent; }
      while (a.depth > b.depth) a = a.parent;
      while (a !== b) { path.push(b); a = a.parent; b = b.parent; }
      while (this.at !== a) this.undo();
      for (const node of path.reverse()) {
        node.parent.next = node;
        this.redo();
      }
    } finally {
      this.onChange = notify;
    }
    notify();
  }

  /** The steps shown in the strip: from the start, through the current step, on to the tip of its branch. */
  get line() {
    const nodes = [];
    for (let n = this.at; n; n = n.parent) nodes.unshift(n);
    for (let n = this.at.next; n; n = n.next) nodes.push(n);
    return nodes;
  }

  get canUndo() { return !!this.at.parent; }
  get canRedo() { return !!this.at.next; }
  get undoLabel() { return this.at.cmd?.label; }
  get redoLabel() { return this.at.next?.cmd.label; }
}
