// The app shares the remote protocol (../src/remote/protocol.ts) with the core and the relay
// instead of copying it. Metro watches that folder, and also resolves its imports (tweetnacl) from this app's node_modules,
// which is the only node_modules an EAS build installs.
const { getDefaultConfig } = require("expo/metro-config");
const path = require("path");

const config = getDefaultConfig(__dirname);
config.watchFolders = ["../src/remote"].map((p) => path.resolve(__dirname, p));
config.resolver.nodeModulesPaths = [path.resolve(__dirname, "node_modules")];

module.exports = config;
