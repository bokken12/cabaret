import "./style.css";

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { StrictMode, useState } from "react";
import { createRoot } from "react-dom/client";

import type { Identity } from "./api.generated";
import { Change } from "./change/Change";
import { Home, type HomePlace } from "./home/Home";
import { host } from "./host";
import { refresh } from "./live";
import { Navigation, useRoute } from "./routes";
import { Boundary } from "./boundary";
import { Working } from "./shell";
import { SignIn } from "./signing";
import { Viewed } from "./viewing";

// A failure is the core's answer, which asking again does not change; what may have changed is
// for `useLatest` to tell.
const queries = new QueryClient({
  defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false, refetchOnReconnect: false } },
});
host.onMoved?.(() => void refresh(queries));
document.documentElement.classList.add(host.kind);

function App({ viewer }: { viewer: Identity | null }) {
  const [route, navigate] = useRoute();
  const [place, setPlace] = useState<HomePlace>({ spots: {} });
  return (
    <Navigation value={navigate}>
      <Working>
        <Boundary route={route}>
          {route.kind === "home" ? (
            <Home key={viewer} place={place} onPlace={setPlace} />
          ) : (
            <Change key={`${route.change}@${route.land} ${viewer}`} {...route} />
          )}
        </Boundary>
      </Working>
    </Navigation>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {host.signing === "in" ? (
      <SignIn />
    ) : (
      <QueryClientProvider client={queries}>
        <Viewed queries={queries}>{(viewer) => <App viewer={viewer} />}</Viewed>
      </QueryClientProvider>
    )}
  </StrictMode>,
);
