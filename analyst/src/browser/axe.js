const { violations } = await axe.run(document, {
  runOnly: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"],
  resultTypes: ["violations"],
});
const NODES_MAX = 5;
const RULES_MAX = 20;
const criteria = (tags) =>
  tags
    .map((tag) => /^wcag(\d)(\d)(\d+)$/.exec(tag))
    .filter((found) => found !== null)
    .map(([, principle, guideline, criterion]) => `${principle}.${guideline}.${criterion}`)
    .join(", ");
return violations.slice(0, RULES_MAX).flatMap(({ id, help, tags, impact, nodes }) =>
  nodes.slice(0, NODES_MAX).map((node) => ({
    area: "accessibility",
    rule: id,
    element: `${node.target.flat().join(" ")} ${node.html}`.slice(0, 280),
    detail: `${help} (WCAG ${criteria(tags)}, ${impact}, ${nodes.length} on this page)`,
  })),
);
