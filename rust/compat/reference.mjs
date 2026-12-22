import { DependencyGraph, createServiceRegistry } from '../../dist/runtime/manager/DependencyGraph.js';
import { selectArtifactPlatform } from '../../dist/runtime/setup/artifact-platform.js';

const capture = (fn) => { try { return { ok: fn() }; } catch (error) { return { error: error.message }; } };
export function plan(request) {
  if (request.schemaVersion !== 'service-lasso-rust-snapshot.v1') throw new Error('Unsupported snapshot schemaVersion');
  const graph = new DependencyGraph(createServiceRegistry(request.services.map(manifest => ({ manifest }))));
  const response = {
    nodes: capture(() => graph.listNodes()),
    edges: capture(() => graph.listEdges()),
    globalStartupOrder: capture(() => graph.getGlobalStartupOrder()),
    globalShutdownOrder: capture(() => graph.getGlobalShutdownOrder()),
    platforms: capture(() => request.services.map(service => ({ id: service.id, selection: selectArtifactPlatform(service.artifact?.platforms, request.platform, request.arch) }))),
  };
  if (request.serviceId !== undefined) {
    response.serviceDependencies = capture(() => graph.getServiceDependencies(request.serviceId));
    response.startupOrder = capture(() => graph.getStartupOrder(request.serviceId));
    response.reverseDependencies = capture(() => graph.getReverseDependencies(request.serviceId));
  }
  if (request.providerServiceId !== undefined) response.endpointCutoverImpact = capture(() => graph.getEndpointCutoverImpact(request.providerServiceId, request.changedEndpointIds));
  return response;
}
if (process.argv[1] && import.meta.url === new URL(process.argv[1], 'file:').href) {
  process.stdin.setEncoding('utf8');
  let input = ''; for await (const chunk of process.stdin) input += chunk;
  console.log(JSON.stringify(plan(JSON.parse(input))));
}
