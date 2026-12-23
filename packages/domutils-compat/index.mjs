// Preserve named exports for ESM clients without relying on CJS detection.
export * from "domutils-upstream";
export { isTag, isCDATA, isText, isComment, isDocument, hasChildren } from "domhandler";
export const findOneChild = (test, nodes) => nodes.find(test);
