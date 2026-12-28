export const MUTATION_SHARD_COUNT_MIN = 1;
export const MUTATION_SHARD_COUNT_MAX = 31;

export function isValidMutationShardCount(value: number): boolean {
  return (
    Number.isInteger(value) &&
    value >= MUTATION_SHARD_COUNT_MIN &&
    value <= MUTATION_SHARD_COUNT_MAX
  );
}

export function formatShardLabel(
  shardIndex: number | null | undefined,
  shardCount: number | null | undefined,
): string | null {
  if (
    shardIndex === null ||
    shardIndex === undefined ||
    shardCount === null ||
    shardCount === undefined
  ) {
    return null;
  }
  if (!isValidMutationShardCount(shardCount)) {
    return null;
  }
  if (!Number.isInteger(shardIndex) || shardIndex < 0 || shardIndex >= shardCount) {
    return null;
  }
  return `shard ${shardIndex}/${shardCount}`;
}
