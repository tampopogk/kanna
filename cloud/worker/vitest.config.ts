import { cloudflareTest, readD1Migrations } from "@cloudflare/vitest-plugin";
import { defineConfig } from "vite-plus";

export default defineConfig({
	plugins: [
		cloudflareTest(async () => ({
			config: true,
			miniflare: {
				bindings: {
					TEST_PROVIDER: "on",
					RELAY_TOKEN: "relay-token-for-tests",
					APPLE_SERVICES_ID: "test.services",
					TEST_MIGRATIONS: await readD1Migrations("./migrations"),
				},
			},
		})),
	],
	test: {
		setupFiles: ["./test/setup.ts"],
	},
});
