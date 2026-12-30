import "./style.css";

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { Home } from "./home/Home";
import { host } from "./host";

// A failure is the core's answer, which asking again does not change.
const queries = new QueryClient({ defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false } } });
host.onMoved(() => void queries.invalidateQueries());
document.documentElement.classList.add(host.kind);

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <QueryClientProvider client={queries}>
      <Home />
    </QueryClientProvider>
  </StrictMode>,
);
