// The documentation consumers require CommonJS; the maintained minifier is ESM.
exports.minify = async (html, options) => {
  const { minify } = await import("html-minifier");
  return minify(html, options);
};
