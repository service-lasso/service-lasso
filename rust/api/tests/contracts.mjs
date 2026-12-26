// Emit only public wire metadata using the reference handler. Never load runtime services.
import {handleServiceLassoMcpJsonRpcRequest as rpc} from '../../../dist/runtime/operator/mcp.js';
import {SUPPORTED_PROTOCOL_VERSIONS} from '@modelcontextprotocol/sdk/types.js';
import {readFileSync,writeFileSync} from 'node:fs';
import {deepStrictEqual} from 'node:assert/strict';

const get = async method => (await rpc({version:'0.1.0'}, {jsonrpc:'2.0',id:1,method})).result;
const contracts = {
  versions:SUPPORTED_PROTOCOL_VERSIONS,
  init:await get('initialize'),
  tools:(await get('tools/list')).tools,
  resources:(await get('resources/list')).resources,
  templates:(await get('resources/templates/list')).resourceTemplates,
};
const path = new URL('../src/mcp-contracts.json',import.meta.url);
if (process.argv.includes('--regenerate')) writeFileSync(path, JSON.stringify(contracts,null,2)+'\n');
else deepStrictEqual(JSON.parse(readFileSync(path)), contracts);

// Generate metadata only. This inert fixture grants no execution capabilities.
const {getServiceLassoMcpCapabilities} = await import('../../../dist/runtime/operator/mcp.js');
const guarded = getServiceLassoMcpCapabilities({
  version:'0.1.0',discovered:[],workspaceRoot:process.cwd(),
  mcpOperatingMode:'guarded',guardedActionFacade:{}
}).tools.filter(tool=>!contracts.tools.some(t=>t.name===tool.name));
const guardedPath = new URL('../src/mcp-guarded.json',import.meta.url);
if (process.argv.includes('--regenerate')) writeFileSync(guardedPath,JSON.stringify(guarded,null,2)+'\n');
else deepStrictEqual(JSON.parse(readFileSync(guardedPath)),JSON.parse(JSON.stringify(guarded)));
