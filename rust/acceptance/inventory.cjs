// Run from the Core checkout. No runtime credentials, live state or route probes.
const fs = require("node:fs"),
  assert = require("node:assert/strict");
const parser = require(
  require.resolve("@babel/parser", { paths: [process.cwd()] }),
);
const read = (f) => fs.readFileSync(f, "utf8");
const digest = (value) =>
  require("node:crypto")
    .createHash("sha256")
    .update(JSON.stringify(value))
    .digest("hex");
const branches = [],
  literals = new Map(),
  tools = [],
  exportsList = [],
  delegates = [];
const dispatch = new Set([
  "src/server/index.ts",
  "src/runtime/broker/proxy.ts",
  "src/runtime/operator/mcp.ts",
  "packages/core/index.d.ts",
]);
const files = fs
  .readdirSync("src", { recursive: true })
  .filter((f) => f.endsWith(".ts"))
  .map((f) => "src/" + f.replaceAll("\\", "/"))
  .sort();
for (const file of [...new Set([...dispatch, ...files])]) {
  const source = read(file);
  const ast = parser.parse(source, {
    sourceType: "module",
    plugins: [["typescript", { dts: file.endsWith(".d.ts") }]],
  });
  const text = (n) => source.slice(n.start, n.end).replace(/\s+/g, " ").trim();
  function visit(n, parents = [], fn = "module") {
    if (!n || !n.type || !n.loc) return;
    const site = file + "#L" + n.loc.start.line;
    if (n.type === "FunctionDeclaration") fn = n.id?.name || fn;
    if (
      n.type === "ExportNamedDeclaration" &&
      n.declaration &&
      !["TSInterfaceDeclaration", "TSTypeAliasDeclaration"].includes(n.declaration.type) &&
      file.endsWith(".d.ts")
    ) {
      let d = n.declaration;
      exportsList.push(
        ...(d.id ? [d.id.name] : d.declarations.map((v) => v.id.name)),
      );
    }
    if (
      file === "src/runtime/operator/mcp.ts" &&
      n.type === "TSTypeAliasDeclaration" &&
      n.id.name === "ServiceLassoMcpToolName"
    )
      tools.push(...n.typeAnnotation.types.map((x) => x.literal.value));
    if (n.type === "StringLiteral" && n.value.startsWith("/api/")) {
      if (!literals.has(n.value)) literals.set(n.value, []);
      literals.get(n.value).push(site);
    }
    if (
      dispatch.has(file) &&
      n.type === "CallExpression" &&
      n.callee.type === "Identifier" &&
      /^(?:handle|resolve).*?(?:Route|Request|Alias|Proxy)/.test(n.callee.name)
    ) {
      delegates.push({ site, fn, callee: n.callee.name });
    }
    const cond =
      n.type === "IfStatement"
        ? n.test
        : n.type === "SwitchStatement"
          ? n.discriminant
          : n.type === "SwitchCase"
            ? n.test
            : null;
    if (cond && dispatch.has(file)) {
      const rule = text(cond);
      const alias = fn === "resolveSecretsBrokerAdminAliasPath";
      if (
        alias ||
        /pathname|pathParts|request\.method|^resource ===|^action ===|^method ===/.test(
          rule,
        ) ||
        (n.type === "SwitchCase" &&
          parents.some((p) => p.includes("pathParts")))
      ) {
        branches.push({ site, fn, parents, rule });
        parents = [...parents, rule];
      }
    }
    for (const val of Object.values(n))
      for (const child of Array.isArray(val) ? val : [val])
        if (child?.loc && child.type) visit(child, parents, fn);
  }
  visit(ast);
}
async function inventory() {
  const { getServiceLassoMcpCapabilities: capabilities } =
    await import("../../dist/runtime/operator/mcp.js");
  // Discovery only. No tool is invoked with this deliberately empty facade.
  const context = {
    discovered: [],
    version: "0.1.0",
    mcpOperatingMode: "guarded",
    workspaceRoot: process.cwd(),
    guardedActionFacade: {},
  };
  const api = capabilities(context);
  const descriptors = api.tools;
  assert.deepEqual(descriptors.map((t) => t.name).sort(), tools.sort());
  // Overloads describe a single exported value. Compare its actual JS entry
  // with both the declaration inventory and the frozen reference.
  const names = [...new Set(exportsList)];
  const entry = await import("../../packages/core/index.js");
  assert.deepEqual(Object.keys(entry).sort(), [...names].sort());
  const result = {
    decisions: branches.map(({ site, fn, parents, rule }) =>
      [site.split("#")[0], fn, ...parents, rule].join(" | "),
    ),
    delegates: delegates.map(({ site, fn, callee }) =>
      [site.split("#")[0], fn, callee].join(" | "),
    ),
    literals: [...literals.keys()].sort(),
    tools: Object.fromEntries(descriptors.map((t) => [t.name, digest(t)])),
    resources: api.resources.map((r) => r.uri),
    templates: api.resourceTemplates.map((t) => t.uriTemplate),
    exportsList: names,
  };
  const path = __dirname + "/reference.json";
  if (process.argv.includes("--record"))
    fs.writeFileSync(path, JSON.stringify(result, null, 2) + "\n");
  else
    assert.deepEqual(
      result,
      JSON.parse(read(path)),
      "Reference inventory drift. Review changed cases before recording.",
    );
  console.log(
    JSON.stringify(
      Object.fromEntries(
        Object.entries(result).map(([name, values]) => [
          name,
          Object.keys(values).length,
        ]),
      ),
    ),
  );
}
inventory().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});
