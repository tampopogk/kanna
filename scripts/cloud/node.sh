cloud_node_fits() {
	command -v node >/dev/null && node -e 'const [a,b]=process.versions.node.split(".").map(Number); process.exit((a===22&&b>=23)||(a===24&&b>=22)||(a===26&&b>=12)||a>26?0:1)'
}
if ! cloud_node_fits; then
	for nvm in "${NVM_DIR:-$HOME/.nvm}/nvm.sh" "$(brew --prefix nvm 2>/dev/null)/nvm.sh"; do
		if [ -s "$nvm" ]; then
			. "$nvm" >/dev/null
			nvm use 26 >/dev/null 2>&1 || true
			break
		fi
	done
fi
cloud_node_fits || {
	echo "cf needs Node 22.23, 24.22 or 26.12 or newer; this is $(node -v 2>/dev/null || echo 'no node')" >&2
	exit 1
}
