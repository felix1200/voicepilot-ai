import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import WebApp from "./WebApp";
import { getPlatformKind } from "./services/platform";
import "./styles.css";

if (getPlatformKind() === "desktop") {
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode><App /></React.StrictMode>,
  );
} else {
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode><WebApp /></React.StrictMode>,
  );
  if ("serviceWorker" in navigator) {
    window.addEventListener("load", () => {
      void navigator.serviceWorker.register("/sw.js").catch(() => undefined);
    });
  }
}
