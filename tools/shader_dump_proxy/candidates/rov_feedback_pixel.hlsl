// ROV visibility pixel shader using 32-bit atomic operations.
// ROV serialization preserves the max-key comparison for overlapping pixel
// shader invocations in the same draw. Cross-draw ordering still depends on
// the engine's UAV synchronization.

RasterizerOrderedStructuredBuffer<uint2> RWVisibilityStructuredBuffer : register(u0);

cbuffer SceneInfo : register(b0)
{
    float4 _sceneInfoPrefix[23] : packoffset(c0);
    float2 screenSize : packoffset(c23.x);
};

void mainPS(float4 position : SV_Position, uint meshletId : MESHLET_ID)
{
    uint pixelX = (uint)position.x;
    uint pixelY = (uint)position.y;
    uint tilesPerColumn = ((uint)(screenSize.y + 3.0f)) >> 2;
    uint tileIndex = tilesPerColumn * (pixelX >> 2) + (pixelY >> 2);
    uint elementIndex = (tileIndex << 4) | ((pixelY << 2) & 12u) | (pixelX & 3u);
    uint newDepth = asuint(position.z);

    uint2 current = RWVisibilityStructuredBuffer[elementIndex];
    if (newDepth > current.y ||
        (newDepth == current.y && meshletId > current.x))
    {
        RWVisibilityStructuredBuffer[elementIndex] = uint2(meshletId, newDepth);
    }
}
