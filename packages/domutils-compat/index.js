// Older css-select adapters expect these domhandler predicates on domutils.
// Keep traversal, ordering and subset removal in upstream domutils 4.
const { isTag, isCDATA, isText, isComment, isDocument, hasChildren } = require("domhandler");
module.exports = {
  ...require("domutils-upstream"),
  isTag, isCDATA, isText, isComment, isDocument, hasChildren,
  findOneChild: (test, nodes) => nodes.find(test),
};
