// A PNG writer with no dependency at all.
//
// A frame of Rive output has to become a file the rest of OR already knows how to
// stitch, and every existing companion writes `frame-0000.png`. Linking libpng or
// zlib from the helper would add a third platform-dependent library to the install
// story for no benefit: PNG's compression stream is allowed to consist of STORED
// deflate blocks, which is a length prefix and a copy. The files are larger than a
// compressed write and every decoder reads them, which is the right trade for an
// intermediate that is deleted after the stitch.
#pragma once

#include <cstdio>
#include <cstdint>
#include <cstring>
#include <string>
#include <vector>

namespace orrive
{
namespace png
{
inline uint32_t crc_table_entry(uint32_t index)
{
    uint32_t value = index;
    for (int bit = 0; bit < 8; ++bit)
        value = (value & 1u) ? (0xEDB88320u ^ (value >> 1)) : (value >> 1);
    return value;
}

inline uint32_t crc32(const uint8_t* data, size_t size, uint32_t seed = 0)
{
    uint32_t crc = seed ^ 0xFFFFFFFFu;
    for (size_t i = 0; i < size; ++i)
        crc = crc_table_entry((crc ^ data[i]) & 0xFFu) ^ (crc >> 8);
    return crc ^ 0xFFFFFFFFu;
}

inline uint32_t adler32(const uint8_t* data, size_t size)
{
    uint32_t a = 1, b = 0;
    for (size_t i = 0; i < size; ++i)
    {
        a = (a + data[i]) % 65521u;
        b = (b + a) % 65521u;
    }
    return (b << 16) | a;
}

inline void put_u32(std::vector<uint8_t>& out, uint32_t value)
{
    out.push_back(static_cast<uint8_t>(value >> 24));
    out.push_back(static_cast<uint8_t>(value >> 16));
    out.push_back(static_cast<uint8_t>(value >> 8));
    out.push_back(static_cast<uint8_t>(value));
}

inline void chunk(std::vector<uint8_t>& out,
                  const char type[4],
                  const uint8_t* body,
                  size_t size)
{
    put_u32(out, static_cast<uint32_t>(size));
    const size_t type_at = out.size();
    out.insert(out.end(), type, type + 4);
    if (size > 0)
        out.insert(out.end(), body, body + size);
    // The CRC covers the type and the body, never the length.
    uint32_t crc = crc32(out.data() + type_at, size + 4);
    put_u32(out, crc);
}

/// Writes RGBA8 pixels as a PNG, rows top to bottom.
inline bool write(const std::string& path,
                  const uint8_t* rgba,
                  uint32_t width,
                  uint32_t height)
{
    std::vector<uint8_t> out;
    out.reserve(static_cast<size_t>(width) * height * 4u + 1024u);
    const uint8_t signature[8] = {0x89, 'P', 'N', 'G', 0x0D, 0x0A, 0x1A, 0x0A};
    out.insert(out.end(), signature, signature + 8);

    std::vector<uint8_t> ihdr;
    put_u32(ihdr, width);
    put_u32(ihdr, height);
    ihdr.push_back(8); // bit depth
    ihdr.push_back(6); // colour type: truecolour with alpha
    ihdr.push_back(0); // deflate
    ihdr.push_back(0); // adaptive filtering
    ihdr.push_back(0); // no interlace
    chunk(out, "IHDR", ihdr.data(), ihdr.size());

    // Raw scanlines, each preceded by its filter byte (0 = none).
    std::vector<uint8_t> raw;
    raw.reserve(static_cast<size_t>(height) * (static_cast<size_t>(width) * 4u + 1u));
    for (uint32_t y = 0; y < height; ++y)
    {
        raw.push_back(0);
        const uint8_t* row = rgba + static_cast<size_t>(y) * width * 4u;
        raw.insert(raw.end(), row, row + static_cast<size_t>(width) * 4u);
    }

    // zlib stream holding STORED deflate blocks: no compression, no dependency.
    std::vector<uint8_t> z;
    z.reserve(raw.size() + raw.size() / 65535u * 5u + 16u);
    z.push_back(0x78); // CMF: deflate, 32K window
    z.push_back(0x01); // FLG: no dictionary, check bits make (CMF<<8|FLG) % 31 == 0
    size_t at = 0;
    while (at < raw.size())
    {
        const size_t take = std::min<size_t>(65535u, raw.size() - at);
        const bool last = at + take == raw.size();
        z.push_back(last ? 1 : 0); // BFINAL, BTYPE=00 (stored)
        z.push_back(static_cast<uint8_t>(take));
        z.push_back(static_cast<uint8_t>(take >> 8));
        z.push_back(static_cast<uint8_t>(~take));
        z.push_back(static_cast<uint8_t>((~take) >> 8));
        z.insert(z.end(), raw.begin() + at, raw.begin() + at + take);
        at += take;
    }
    put_u32(z, adler32(raw.data(), raw.size()));
    chunk(out, "IDAT", z.data(), z.size());
    chunk(out, "IEND", nullptr, 0);

    std::FILE* file = std::fopen(path.c_str(), "wb");
    if (!file)
        return false;
    const bool wrote = std::fwrite(out.data(), 1, out.size(), file) == out.size();
    std::fclose(file);
    return wrote;
}
} // namespace png
} // namespace orrive
