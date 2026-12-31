/** Saying what went wrong in drawing a page, rather than leaving nothing of it. */

import { Component, type ReactNode } from "react";

import type { Route } from "./routes";

type Props = { route: Route; children: ReactNode };

export class Boundary extends Component<Props, { error?: Error }> {
  override state: { error?: Error } = {};

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  override componentDidUpdate({ route }: Props) {
    if (route !== this.props.route && this.state.error !== undefined) {
      this.setState({ error: undefined });
    }
  }

  override render() {
    const { error } = this.state;
    return error === undefined ? (
      this.props.children
    ) : (
      <main className="failed">
        <p>{error.message}</p>
        <button onClick={() => this.setState({ error: undefined })}>Try again</button>
      </main>
    );
  }
}
