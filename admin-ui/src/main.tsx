import "./styles.css";
import { QueryClientProvider } from "@tanstack/react-query";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { createQueries } from "./api/queries";
import { App } from "./app/App";
import { I18nProvider, loadLanguage } from "./i18n";
import { takeToken } from "./pages/auth/token";

// Before anything else: the secret of the link must not stay in the address and in the history of the browser.
takeToken();

const root = document.getElementById("root");
if (!root) throw new Error("no #root");
const initial = await loadLanguage();
createRoot(root).render(
  <StrictMode>
    <I18nProvider initial={initial}>
      <QueryClientProvider client={createQueries()}>
        <App />
      </QueryClientProvider>
    </I18nProvider>
  </StrictMode>,
);
