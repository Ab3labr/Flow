import ReactDOM from "react-dom/client";
import "@fontsource-variable/inter";
import "../index.css";
import { PerformanceBar } from "./PerformanceBar";
import { isTauriApp } from "../services/env";

if (isTauriApp) document.documentElement.classList.add("tauri");
document.documentElement.classList.add("performance-window");

ReactDOM.createRoot(document.getElementById("root")!).render(<PerformanceBar />);
