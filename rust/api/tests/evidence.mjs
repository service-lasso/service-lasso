// Keep only public names from actual SDK responses.
import { Client as SdkClient } from "@modelcontextprotocol/sdk/client/index.js";
import assert from "node:assert/strict";

const tools = new Set(),
  resources = new Set(),
  templates = new Set(),
  denied = new Set();

export class Client extends SdkClient {
  async callTool(request, ...args) {
    const result = await super.callTool(request, ...args);
    assert.match(request.name, /^service_lasso_[a-z_]+$/);
    if (result.isError) denied.add(request.name);
    else {
      const data = result.structuredContent;
      assert.ok(data?.contractVersion);
      // A preview or failed dispatch is not evidence for a write.
      if (
        (data.contractVersion === "service-lasso-mcp-operation-accepted.v1"
          ? data.operation?.status === "succeeded"
          : data.contractVersion !== "service-lasso-mcp-guarded-action.v1") ||
        (data.ok === true && data.status === "succeeded")
      )
        tools.add(request.name);
    }
    return result;
  }

  async readResource(request, ...args) {
    const result = await super.readResource(request, ...args);
    assert.equal(result.contents[0].uri, request.uri);
    assert.ok(JSON.parse(result.contents[0].text).contractVersion);
    assert.match(
      request.uri,
      /^servicelasso:\/\/[a-z-]+(?:\/[a-z-]+(?:\/[a-z-]+)?)?$/,
    );
    if (request.uri.startsWith("servicelasso://services/"))
      templates.add(
        request.uri.replace(/\/services\/[^/]+/, "/services/{serviceId}"),
      );
    else resources.add(request.uri);
    return result;
  }
}

export function evidence() {
  return Object.fromEntries(
    Object.entries({ tools, resources, templates, denied }).map(
      ([key, names]) => [key, [...names].sort()],
    ),
  );
}
