import { bindings, defineConfig, exports } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

const channels = {
	production: {
		name: "kanna-cloud",
		domain: "cloud.kanna.build",
		database: "kanna-cloud",
		audiences: "dev.kanna.app,build.kanna.app",
		limits: "1001",
		appleServicesId: "",
		githubClientId: "",
	},
	staging: {
		name: "kanna-cloud-staging",
		domain: "cloud-staging.kanna.build",
		database: "kanna-cloud-staging",
		audiences: "dev.kanna.app.staging,build.kanna.app,dev.kanna.phone",
		limits: "1002",
		appleServicesId: "build.kanna.cloud.staging",
		githubClientId: "Ov23liVXds0uiKOzKjdC",
	},
} as const;

export default defineConfig(({ mode }) => {
	const channel = mode === "production" || mode === "staging" ? channels[mode] : null;
	return {
		accountId: "23473e6a02ece0ef5ea87a6b832b8157",
		worker: {
			name: channel?.name ?? "kanna-cloud-dev",
			domains: channel ? [channel.domain] : [],
			compatibilityDate: "2026-12-08",
			entrypoint,
			exports: {
				Remote: exports.durableObject({ storage: "sqlite" }),
			},
			env: {
				DB: bindings.d1(
					channel
						? { name: channel.database }
						: { name: "kanna-cloud-dev", id: "00000000-0000-4000-8000-00000000c10d" },
				),
				LIMIT: bindings.rateLimit({
					namespace: channel?.limits ?? "1000",
					simple: { limit: 120, period: 60 },
				}),
				APPLE_AUDIENCES: bindings.text<string>(
					channel?.audiences ?? "dev.kanna.app.dev,dev.kanna.phone",
				),
				APPLE_SERVICES_ID: bindings.text<string>(channel?.appleServicesId ?? ""),
				GITHUB_CLIENT_ID: bindings.text<string>(channel?.githubClientId ?? ""),
				TEST_PROVIDER: bindings.secret(),
				RELAY_TOKEN: bindings.secret(),
				GITHUB_CLIENT_SECRET: bindings.secret(),
			},
		},
	};
});
