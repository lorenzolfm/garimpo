import type {
  CheckOutcomeName,
  DataSourceFeedView,
  DataSourceView,
  FeedTypeName,
  TokenAccessName,
} from "$lib/data-sources";
import {
  DataSourceCheckOutcome,
  DataSourceFeedType,
  DataSourceTokenAccess,
  type DataSource,
  type DataSourceFeed,
} from "$lib/proto/garimpo/v1/data_sources";
import { timestampToIso } from "$lib/server/auth";
import {
  InvalidResponseError,
  authMetadata,
  dataSources,
  describeGrpcError,
  grpcStatusToHttp,
  unary,
} from "$lib/server/grpc";

const GRAFANA_TIMEOUT_MS = 60_000;

export function feedTypeFromProto(type: DataSourceFeedType): FeedTypeName {
  switch (type) {
    case DataSourceFeedType.PROMETHEUS:
      return "prometheus";
    case DataSourceFeedType.LOKI:
      return "loki";
    case DataSourceFeedType.TEMPO:
      return "tempo";
    default:
      throw new InvalidResponseError(`Unexpected DataSourceFeedType: ${String(type)}`);
  }
}

function outcomeFromProto(outcome: DataSourceCheckOutcome): CheckOutcomeName {
  switch (outcome) {
    case DataSourceCheckOutcome.HEALTHY:
      return "healthy";
    case DataSourceCheckOutcome.UNREACHABLE:
      return "unreachable";
    case DataSourceCheckOutcome.REDIRECTED:
      return "redirected";
    case DataSourceCheckOutcome.NOT_GRAFANA:
      return "not-grafana";
    case DataSourceCheckOutcome.TOKEN_REFUSED:
      return "token-refused";
    case DataSourceCheckOutcome.NO_USABLE_FEED:
      return "no-usable-feed";
    default:
      throw new InvalidResponseError(`Unexpected DataSourceCheckOutcome: ${String(outcome)}`);
  }
}

function accessFromProto(access: DataSourceTokenAccess): TokenAccessName {
  switch (access) {
    case DataSourceTokenAccess.VIEWER:
      return "viewer";
    case DataSourceTokenAccess.ELEVATED:
      return "elevated";
    case DataSourceTokenAccess.UNKNOWN:
      return "unknown";
    default:
      throw new InvalidResponseError(`Unexpected DataSourceTokenAccess: ${String(access)}`);
  }
}

function feedView(raw: DataSourceFeed): DataSourceFeedView {
  return {
    publicId: raw.publicId,
    uid: raw.uid,
    name: raw.name,
    type: feedTypeFromProto(raw.type),
    missingSince: timestampToIso(raw.missingSince),
  };
}

function dataSourceView(raw: DataSource | undefined): DataSourceView {
  if (!raw) {
    throw new InvalidResponseError("DataSourcesService returned no data source");
  }
  return {
    publicId: raw.publicId,
    name: raw.name,
    baseUrl: raw.baseUrl,
    enabled: raw.enabled,
    tokenAccess: accessFromProto(raw.tokenAccess),
    lastCheckedAt: timestampToIso(raw.lastCheckedAt),
    lastCheckOutcome: outcomeFromProto(raw.lastCheckOutcome),
    feeds: raw.feeds.map(feedView),
  };
}

export async function listDataSources(session: string): Promise<DataSourceView[]> {
  const client = dataSources();
  const response = await unary(client, client.list, {}, { metadata: authMetadata(session) });
  return response.dataSources.map(dataSourceView);
}

export async function connectDataSource(
  session: string,
  input: { name: string; baseUrl: string; token: string; allowPlainHttp: boolean },
): Promise<DataSourceView> {
  const client = dataSources();
  const response = await unary(client, client.connect, input, {
    metadata: authMetadata(session),
    timeoutMs: GRAFANA_TIMEOUT_MS,
  });
  return dataSourceView(response.dataSource);
}

export async function checkDataSource(
  session: string,
  publicId: string,
): Promise<{ source: DataSourceView; failure: string | null }> {
  const client = dataSources();
  const response = await unary(
    client,
    client.check,
    { publicId },
    { metadata: authMetadata(session), timeoutMs: GRAFANA_TIMEOUT_MS },
  );
  return { source: dataSourceView(response.dataSource), failure: response.failure ?? null };
}

export async function updateDataSource(
  session: string,
  input: { publicId: string; name: string; enabled: boolean; token?: string },
): Promise<DataSourceView> {
  const client = dataSources();
  const response = await unary(client, client.update, input, {
    metadata: authMetadata(session),
    timeoutMs: GRAFANA_TIMEOUT_MS,
  });
  return dataSourceView(response.dataSource);
}

export async function disconnectDataSource(session: string, publicId: string): Promise<void> {
  const client = dataSources();
  await unary(client, client.disconnect, { publicId }, { metadata: authMetadata(session) });
}

export interface MappingSuggestion {
  serviceNames: string[];
  namespaces: string[];
  tempoServices: string[];
}

export async function suggestMapping(
  session: string,
  projectPublicId: string,
  feedPublicIds: string[],
): Promise<MappingSuggestion> {
  const client = dataSources();
  const response = await unary(
    client,
    client.suggestMapping,
    { projectPublicId, feedPublicIds },
    { metadata: authMetadata(session), timeoutMs: GRAFANA_TIMEOUT_MS },
  );
  return {
    serviceNames: response.serviceNames,
    namespaces: response.namespaces,
    tempoServices: response.tempoServices,
  };
}

export function dataSourcesProblem(caught: unknown): { status: number; message: string } {
  const info = describeGrpcError(caught, { service: "control" });
  return { status: grpcStatusToHttp(info.code), message: info.message };
}
