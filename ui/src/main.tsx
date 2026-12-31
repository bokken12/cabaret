import "./style.css";

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { StrictMode, useState } from "react";
import { createRoot } from "react-dom/client";

import { Change } from "./change/Change";
import { Home, type HomePlace } from "./home/Home";
import { host } from "./host";
import { Navigation, useRoute } from "./routes";

// A failure is the core's answer, which asking again does not change.
const queries = new QueryClient({ defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false } } });
host.onMoved(() => void queries.invalidateQueries());
document.documentElement.classList.add(host.kind);

function App() {
  const [route, navigate] = useRoute();
  const [place, setPlace] = useState<HomePlace>({ spots: {} });
  return (
    <Navigation value={navigate}>
      {route.kind === "home" ? (
        <Home place={place} onPlace={setPlace} />
      ) : (
        <Change key={`${route.change}@${route.land}`} {...route} />
      )}
    </Navigation>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <QueryClientProvider client={queries}>
      <App />
    </QueryClientProvider>
  </StrictMode>,
);
