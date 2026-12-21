import { defineConfig, defineDocs } from 'fumadocs-mdx/config';
import { formatCardSearchText } from './lib/search';

interface MdxJsxAttrLike {
  type: string;
  name?: string;
  value?: string | { value?: string } | null;
}

interface MdxJsxNodeLike {
  type: string;
  name?: string | null;
  attributes?: MdxJsxAttrLike[];
}

function asMdxJsxNode(node: unknown): MdxJsxNodeLike | null {
  if (!node || typeof node !== 'object') return null;
  const candidate = node as MdxJsxNodeLike;
  if (
    candidate.type === 'mdxJsxFlowElement' ||
    candidate.type === 'mdxJsxTextElement'
  ) {
    return candidate;
  }
  return null;
}

function getStringAttribute(
  node: MdxJsxNodeLike,
  attrName: string,
): string | undefined {
  for (const attr of node.attributes ?? []) {
    if (attr.type !== 'mdxJsxAttribute' || attr.name !== attrName) continue;
    if (typeof attr.value === 'string') return attr.value;
    if (
      attr.value &&
      typeof attr.value === 'object' &&
      typeof attr.value.value === 'string'
    ) {
      return attr.value.value;
    }
  }
  return undefined;
}

function extractReadableJsxText(node: MdxJsxNodeLike): string | undefined {
  if (node.name === 'Card') {
    const text = formatCardSearchText(
      getStringAttribute(node, 'title'),
      getStringAttribute(node, 'description'),
    );
    return text.length > 0 ? text : undefined;
  }

  if (node.name === 'File') {
    const name = getStringAttribute(node, 'name')?.trim();
    return name && name.length > 0 ? name : undefined;
  }

  if (node.name === 'RoleBadge') {
    const role = getStringAttribute(node, 'role')?.trim();
    return role && role.length > 0 ? role : undefined;
  }

  return undefined;
}

export const docs = defineDocs({
  dir: 'content/docs',
});

export default defineConfig({
  mdxOptions: {
    remarkStructureOptions: {
      stringify: {
        filterElement(node) {
          const jsxNode = asMdxJsxNode(node);
          if (jsxNode) {
            if (
              jsxNode.name === 'Card' ||
              jsxNode.name === 'File' ||
              jsxNode.name === 'RoleBadge'
            ) {
              return extractReadableJsxText(jsxNode) ? true : 'children-only';
            }
            return 'children-only';
          }
          return true;
        },
        stringify(node) {
          const jsxNode = asMdxJsxNode(node);
          if (jsxNode) {
            return extractReadableJsxText(jsxNode);
          }
          return undefined;
        },
      },
    },
  },
});
