import { cloudflare } from "@cloudflare/vite-plugin";
import { defineConfig } from "vite-plus";

export default defineConfig({
	plugins: [
		cloudflare({
			persistState: process.env.KANNA_WORKER_STATE
				? { path: process.env.KANNA_WORKER_STATE }
				: true,
			inspectorPort: false,
		}),
	],
	fmt: { useTabs: true },
	lint: {
		options: { typeAware: true, typeCheck: true },
	},
});
