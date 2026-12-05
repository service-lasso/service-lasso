export type ServiceLifecycleAction = "install" | "config" | "start" | "stop" | "restart" | "reload";

export interface ServiceLifecycleActionPolicy {
  permission:
    | "service:install"
    | "service:configure"
    | "service:start"
    | "service:stop"
    | "service:restart"
    | "service:reload";
  sensitive: boolean;
}

const lifecycleActionPolicies: Record<ServiceLifecycleAction, ServiceLifecycleActionPolicy> = {
  install: { permission: "service:install", sensitive: true },
  config: { permission: "service:configure", sensitive: true },
  start: { permission: "service:start", sensitive: true },
  stop: { permission: "service:stop", sensitive: true },
  restart: { permission: "service:restart", sensitive: true },
  reload: { permission: "service:reload", sensitive: true },
};

export function getServiceLifecycleActionPolicy(action: string): ServiceLifecycleActionPolicy | null {
  return Object.prototype.hasOwnProperty.call(lifecycleActionPolicies, action)
    ? lifecycleActionPolicies[action as ServiceLifecycleAction]
    : null;
}
