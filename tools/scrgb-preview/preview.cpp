#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <wincodec.h>
#include <d3d11.h>
#include <dxgi1_4.h>
#include <bcrypt.h>
#include <DirectXPackedVector.h>
#include <wrl/client.h>
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <cwchar>
#include <exception>
#include <string>
#include <vector>

using Microsoft::WRL::ComPtr;
using Pixel = std::array<std::uint16_t, 4>;

struct Failure {
    const char* operation;
    HRESULT result;
};

static void check(HRESULT result, const char* operation) {
    if (FAILED(result)) throw Failure{operation, result};
}

struct Apartment {
    Apartment() { check(CoInitializeEx(nullptr, COINIT_MULTITHREADED), "COM initialization"); }
    ~Apartment() { CoUninitialize(); }
};

static int gamut(IWICBitmapFrameDecode* frame, IWICImagingFactory* factory) {
    // Match the Display P3 profile already recognized by the fitted photo path.
    constexpr std::array<std::uint8_t, 32> expected = {
        0x7e, 0x1c, 0x7e, 0xc5, 0x3e, 0x8e, 0xa3, 0x5f, 0xed, 0x3e, 0x16, 0x9d, 0xee, 0x62, 0x11, 0x5a,
        0xc0, 0x45, 0xf2, 0x6c, 0x7b, 0xc2, 0x56, 0xfa, 0xb1, 0x6a, 0x5c, 0x26, 0xc2, 0x9e, 0xac, 0xbd,
    };
    UINT count = 0;
    if (FAILED(frame->GetColorContexts(0, nullptr, &count)) || count == 0 || count > 16) return 0;
    std::vector<ComPtr<IWICColorContext>> contexts(count);
    std::vector<IWICColorContext*> pointers;
    for (auto& context : contexts) {
        check(factory->CreateColorContext(&context), "creating WIC color context");
        pointers.push_back(context.Get());
    }
    check(frame->GetColorContexts(count, pointers.data(), &count), "reading embedded color contexts");
    for (const auto& context : contexts) {
        WICColorContextType type = WICColorContextUninitialized;
        if (FAILED(context->GetType(&type)) || type != WICColorContextProfile) continue;
        std::array<std::uint8_t, 560> profile{};
        UINT size = 0;
        if (FAILED(context->GetProfileBytes(static_cast<UINT>(profile.size()), profile.data(), &size))
            || (size != 548 && size != 560)) return 0;
        constexpr std::array<std::uint8_t, 32> adobe = {0x30, 0x4f, 0x56, 0x9a, 0x83, 0xc1, 0xe5, 0xed, 0xda, 0xdd, 0xac, 0x54, 0xe9, 0x9e, 0xd0, 0x33, 0x39, 0x33, 0x3d, 0xb0, 0x13, 0x73, 0x8b, 0xb4, 0x99, 0xab, 0x64, 0xf0, 0x49, 0x88, 0x7e, 0x28};
        std::array<std::uint8_t, 32> digest{};
        if (BCryptHash(BCRYPT_SHA256_ALG_HANDLE, nullptr, 0, profile.data(), size,
                       digest.data(), static_cast<ULONG>(digest.size())) != 0) return 0;
        return digest == expected ? 1 : digest == adobe ? 2 : 0;
    }
    return 0;
}

static unsigned orientation(IWICBitmapFrameDecode* frame) {
    ComPtr<IWICMetadataQueryReader> reader;
    if (FAILED(frame->GetMetadataQueryReader(&reader))) return 1;
    for (const wchar_t* query : {L"System.Photo.Orientation", L"/app1/ifd/{ushort=274}", L"/ifd/{ushort=274}"}) {
        PROPVARIANT value{};
        const HRESULT result = reader->GetMetadataByName(query, &value);
        const auto number = value.vt == VT_UI2 ? value.uiVal : 0;
        PropVariantClear(&value);
        if (SUCCEEDED(result) && number >= 1 && number <= 8) return number;
    }
    return 1;
}

struct Image {
    UINT width, height;
    std::vector<Pixel> pixels;
    bool adobe = false;
    std::size_t negative = 0;
    std::size_t above_one = 0;
};

static Pixel pack_half(float red, float green, float blue) {
    using DirectX::PackedVector::XMConvertFloatToHalf;
    return {XMConvertFloatToHalf(red), XMConvertFloatToHalf(green), XMConvertFloatToHalf(blue), 0x3c00};
}

static std::array<float, 65536> linear_samples(bool adobe) {
    std::array<float, 65536> linear{};
    for (std::size_t i = 0; i < linear.size(); ++i) {
        const auto value = float(i) / 65535.f;
        linear[i] = adobe ? std::pow(value, 563.f / 256.f)
                          : value <= .04045f ? value / 12.92f : std::pow((value + .055f) / 1.055f, 2.4f);
    }
    return linear;
}

static void convert_rows(Image& result, const std::vector<Pixel>& block, const std::array<float, 65536>& linear,
                         UINT width, UINT height, UINT top, UINT rows, unsigned turn, bool diagnostics) {
    for (UINT y = top; y < top + rows; ++y) {
        const Pixel* row = block.data() + std::size_t(y - top) * width;
        for (UINT x = 0; x < width; ++x) {
            const auto& sample = row[x];
            const float r = linear[sample[0]], g = linear[sample[1]], b = linear[sample[2]];
            if (sample[3] != 65535) throw Failure{"opaque image required", E_INVALIDARG};
            // Both spaces use D65. Keep signed, out-of-range results through the swap chain.
            const float red = result.adobe ? 1.39835574f * r - .39835574f * g : 1.22494018f * r - .22494018f * g;
            const float green = result.adobe ? g : -.04205695f * r + 1.04205695f * g;
            const float blue = result.adobe ? 1.04292899f * b - .04292899f * g : -.01963755f * r - .07863605f * g + 1.09827360f * b;
            if (diagnostics) {
                result.negative += std::min({red, green, blue}) < 0;
                result.above_one += std::max({red, green, blue}) > 1;
            }
            UINT dx = x, dy = y;
            switch (turn) {
                case 2: dx = width - 1 - x; break;
                case 3: dx = width - 1 - x; dy = height - 1 - y; break;
                case 4: dy = height - 1 - y; break;
                case 5: dx = y; dy = x; break;
                case 6: dx = height - 1 - y; dy = x; break;
                case 7: dx = height - 1 - y; dy = width - 1 - x; break;
                case 8: dx = y; dy = width - 1 - x; break;
            }
            result.pixels[std::size_t(dy) * result.width + dx] = pack_half(red, green, blue);
        }
    }
}

static Image decode(const wchar_t* path, bool diagnostics) {
    ComPtr<IWICImagingFactory> factory;
    check(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&factory)),
          "creating WIC imaging factory");
    ComPtr<IWICBitmapDecoder> decoder;
    check(factory->CreateDecoderFromFilename(path, nullptr, GENERIC_READ, WICDecodeMetadataCacheOnDemand, &decoder),
          "opening image in WIC");
    ComPtr<IWICBitmapFrameDecode> frame;
    check(decoder->GetFrame(0, &frame), "reading image frame");
    const int space = gamut(frame.Get(), factory.Get());
    if (!space) throw Failure{"supported embedded Display P3 or Adobe RGB profile required", E_INVALIDARG};

    UINT width = 0, height = 0;
    check(frame->GetSize(&width, &height), "reading image dimensions");
    if (width == 0 || height == 0 || width > 8192 || height > 8192 || std::uint64_t(width) * height > 32'000'000)
        throw Failure{"unsupported image dimensions", E_INVALIDARG};
    ComPtr<IWICFormatConverter> converter;
    check(factory->CreateFormatConverter(&converter), "creating WIC format converter");
    check(converter->Initialize(frame.Get(), GUID_WICPixelFormat64bppRGBA, WICBitmapDitherTypeNone,
                                nullptr, 0, WICBitmapPaletteTypeCustom), "decoding source RGB samples");

    const auto turn = orientation(frame.Get());
    Image result{turn >= 5 ? height : width, turn >= 5 ? width : height, {}};
    result.adobe = space == 2;
    result.pixels.resize(std::size_t(width) * height);
    const auto linear = linear_samples(result.adobe);
    const UINT stride = width * sizeof(Pixel);
    const UINT rows_per_copy = std::min(height, std::max(1u, 256u * 1024 / stride));
    std::vector<Pixel> block(std::size_t(width) * rows_per_copy);
    for (UINT top = 0; top < height; top += rows_per_copy) {
        const UINT rows = std::min(height - top, rows_per_copy);
        const WICRect rect{0, static_cast<INT>(top), static_cast<INT>(width), static_cast<INT>(rows)};
        check(converter->CopyPixels(&rect, stride, stride * rows, reinterpret_cast<BYTE*>(block.data())),
              "reading source image pixels");
        convert_rows(result, block, linear, width, height, top, rows, turn, diagnostics);
    }
    return result;
}

static LRESULT CALLBACK preview_window(HWND window, UINT message, WPARAM key, LPARAM data) {
    if (message == WM_KEYDOWN && (key == VK_ESCAPE || key == VK_SPACE)) {
        DestroyWindow(window);
        return 0;
    }
    if (message == WM_DESTROY) {
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(window, message, key, data);
}

constexpr DWORD style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;

static void fit_window(HWND window, UINT width, UINT height) {
    RECT old{};
    GetWindowRect(window, &old);
    const auto monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
    MONITORINFO info{sizeof(MONITORINFO)};
    if (!GetMonitorInfoW(monitor, &info)) throw Failure{"getting monitor work area", HRESULT_FROM_WIN32(GetLastError())};
    const auto& area = info.rcWork;
    const LONG avail_width = area.right - area.left, avail_height = area.bottom - area.top;
    const double scale = std::min({1., .8 * avail_width / width, .8 * avail_height / height});
    RECT bounds{0, 0, std::max(1L, std::lround(scale * width)), std::max(1L, std::lround(scale * height))};
    if (!AdjustWindowRectExForDpi(&bounds, style, FALSE, 0, GetDpiForWindow(window)))
        throw Failure{"measuring preview window", HRESULT_FROM_WIN32(GetLastError())};
    const LONG w = bounds.right - bounds.left, h = bounds.bottom - bounds.top;
    const LONG x = std::max(area.left, std::min((old.left + old.right - w) / 2, area.right - w));
    const LONG y = std::max(area.top, std::min((old.top + old.bottom - h) / 2, area.bottom - h));
    if (!SetWindowPos(window, nullptr, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE))
        throw Failure{"fitting preview window", HRESULT_FROM_WIN32(GetLastError())};
}

static HWND make_window(const wchar_t* path, const Image& image) {
    const auto instance = GetModuleHandleW(nullptr);
    WNDCLASSW cls{};
    cls.lpfnWndProc = preview_window;
    cls.hInstance = instance;
    cls.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    cls.lpszClassName = L"RustyFilesScRgbPreview";
    if (!RegisterClassW(&cls)) throw Failure{"registering preview window", HRESULT_FROM_WIN32(GetLastError())};
    POINT cursor{};
    GetCursorPos(&cursor);
    const auto monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTOPRIMARY);
    MONITORINFO info{sizeof(MONITORINFO)};
    if (!GetMonitorInfoW(monitor, &info)) throw Failure{"getting monitor work area", HRESULT_FROM_WIN32(GetLastError())};
    const auto& area = info.rcWork;
    const wchar_t* basename = std::wcsrchr(path, L'\\');
    std::wstring title = image.adobe ? L"DirectLook - Adobe RGB / scRGB - " : L"DirectLook - Display P3 / scRGB - ";
    title += basename ? basename + 1 : path;
    HWND window = CreateWindowW(cls.lpszClassName, title.c_str(), style,
                                area.left, area.top, area.right - area.left, area.bottom - area.top,
                                nullptr, nullptr, instance, nullptr);
    if (!window) throw Failure{"creating preview window", HRESULT_FROM_WIN32(GetLastError())};
    return window;
}

static std::vector<Pixel> rotated(const Image& image, unsigned turn) {
    if (turn == 2) return {image.pixels.rbegin(), image.pixels.rend()};
    std::vector<Pixel> result(image.pixels.size());
    const UINT w = image.width, h = image.height;
    // Work in strips so adjacent writes can reuse the same cache line.
    constexpr UINT strip = 32;
    for (UINT top = 0; top < h; top += strip) {
        const UINT end = std::min(top + strip, h);
        for (UINT x = 0; x < w; ++x) {
            const auto row = std::size_t(turn == 1 ? x : w - 1 - x) * h;
            for (UINT y = top; y < end; ++y)
                result[row + (turn == 1 ? h - 1 - y : y)] = image.pixels[std::size_t(y) * w + x];
        }
    }
    return result;
}

static std::size_t verify_pixels(ID3D11Device* device, ID3D11DeviceContext* context,
                                 ID3D11Texture2D* buffer, const Image& image, unsigned turn) {
    D3D11_TEXTURE2D_DESC desc{};
    buffer->GetDesc(&desc);
    if (desc.Format != DXGI_FORMAT_R16G16B16A16_FLOAT ||
        desc.Width != (turn % 2 ? image.height : image.width) ||
        desc.Height != (turn % 2 ? image.width : image.height))
        throw Failure{"unexpected FP16 swap buffer", E_FAIL};
    desc.Usage = D3D11_USAGE_STAGING;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    desc.BindFlags = desc.MiscFlags = 0;
    ComPtr<ID3D11Texture2D> staging;
    check(device->CreateTexture2D(&desc, nullptr, &staging), "creating verification texture");
    context->CopyResource(staging.Get(), buffer);
    D3D11_MAPPED_SUBRESOURCE mapped{};
    check(context->Map(staging.Get(), 0, D3D11_MAP_READ, 0, &mapped), "reading back FP16 swap buffer");
    std::size_t different = 0;
    for (UINT y = 0; y < desc.Height; ++y) {
        const auto* actual = static_cast<const BYTE*>(mapped.pData) + std::size_t(y) * mapped.RowPitch;
        // Map the readback to the original so a wrong rotation cannot verify itself.
        for (UINT x = 0; x < desc.Width; ++x) {
            const UINT sx = turn == 1 ? y : turn == 2 ? image.width - 1 - x : turn == 3 ? image.width - 1 - y : x;
            const UINT sy = turn == 1 ? image.height - 1 - x : turn == 2 ? image.height - 1 - y : turn == 3 ? x : y;
            const auto& expected = image.pixels[std::size_t(sy) * image.width + sx];
            if (std::memcmp(actual + x * sizeof(Pixel), &expected, sizeof(Pixel))) {
                ++different;
                break;
            }
        }
    }
    context->Unmap(staging.Get(), 0);
    return different;
}

static void run(const wchar_t* path, bool verify, bool rotations) {
    Apartment apartment;
    const Image image = decode(path, verify);
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    check(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                            nullptr, 0, D3D11_SDK_VERSION, &device, nullptr, &context), "creating hardware D3D11 device");
    ComPtr<IDXGIDevice> dxgi;
    check(device.As(&dxgi), "getting DXGI device");
    ComPtr<IDXGIAdapter> adapter;
    check(dxgi->GetAdapter(&adapter), "getting DXGI adapter");
    ComPtr<IDXGIFactory2> factory;
    check(adapter->GetParent(IID_PPV_ARGS(&factory)), "getting DXGI factory");

    const HWND window = make_window(path, image);
    DXGI_SWAP_CHAIN_DESC1 desc{};
    desc.Width = image.width;
    desc.Height = image.height;
    desc.Format = DXGI_FORMAT_R16G16B16A16_FLOAT;
    desc.SampleDesc.Count = 1;
    desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    desc.BufferCount = 2;
    desc.Scaling = DXGI_SCALING_STRETCH;
    desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
    desc.AlphaMode = DXGI_ALPHA_MODE_IGNORE;
    ComPtr<IDXGISwapChain1> base;
    check(factory->CreateSwapChainForHwnd(device.Get(), window, &desc, nullptr, nullptr, &base), "creating FP16 HWND swap chain");
    check(factory->MakeWindowAssociation(window, DXGI_MWA_NO_ALT_ENTER), "disabling exclusive fullscreen");
    ComPtr<IDXGISwapChain3> chain;
    check(base.As(&chain), "getting swap chain color controls");
    constexpr auto space = DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709;
    UINT support = 0;
    check(chain->CheckColorSpaceSupport(space, &support), "checking scRGB presentation");
    if (!(support & DXGI_SWAP_CHAIN_COLOR_SPACE_SUPPORT_FLAG_PRESENT))
        throw Failure{"scRGB presentation unsupported", DXGI_ERROR_UNSUPPORTED};
    auto present = [&](unsigned turn) {
        const UINT width = turn % 2 ? image.height : image.width;
        const UINT height = turn % 2 ? image.width : image.height;
        if (desc.Width != width) {
            check(chain->ResizeBuffers(0, width, height, DXGI_FORMAT_UNKNOWN, 0), "resizing FP16 swap chain");
            desc.Width = width;
            desc.Height = height;
        }
        check(chain->SetColorSpace1(space), "setting scRGB color space");
        ComPtr<ID3D11Texture2D> buffer;
        check(chain->GetBuffer(0, IID_PPV_ARGS(&buffer)), "getting FP16 swap buffer");
        if (turn) {
            const auto pixels = rotated(image, turn);
            context->UpdateSubresource(buffer.Get(), 0, nullptr, pixels.data(), width * sizeof(Pixel), 0);
        } else {
            context->UpdateSubresource(buffer.Get(), 0, nullptr, image.pixels.data(), width * sizeof(Pixel), 0);
        }
        const auto different = verify ? verify_pixels(device.Get(), context.Get(), buffer.Get(), image, turn) : 0;
        fit_window(window, width, height);
        if (!IsWindowVisible(window)) ShowWindow(window, SW_SHOW);
        const HRESULT presented = chain->Present(1, 0);
        if (presented != S_OK) throw Failure{"presenting scRGB frame", presented};
        if (verify) {
            if (rotations) std::printf("degrees=%u ", turn * 90);
            std::printf("FP16 HWND scRGB support=0x%x Present=%08lx dimensions=%ux%u negative=%zu above_one=%zu mismatched_rows=%zu\n",
                        support, presented, width, height, image.negative, image.above_one, different);
            if (different) throw Failure{"FP16 swap buffer readback mismatch", E_FAIL};
        }
    };
    unsigned step = 0;
    present(0);
    if (verify && !SetTimer(window, 1, rotations ? 250 : 700, nullptr)) throw Failure{"starting verification timer", E_FAIL};
    MSG message{};
    BOOL received;
    while ((received = GetMessageW(&message, nullptr, 0, 0)) > 0) {
        if (message.hwnd == window && message.message == WM_TIMER && message.wParam == 1) {
            if (rotations && step < 4) present(++step % 4);
            else DestroyWindow(window);
        } else if (!verify && message.hwnd == window && message.message == WM_KEYDOWN && message.wParam == 'R'
                   && (GetKeyState(VK_CONTROL) & 0x8000) && !(message.lParam & (1L << 30))) {
            present(++step % 4);
        } else DispatchMessageW(&message);
    }
    if (received < 0) throw Failure{"processing preview window messages", HRESULT_FROM_WIN32(GetLastError())};
    if (rotations && step != 4) throw Failure{"rotation verification interrupted", E_ABORT};
}

static void test_rotation() {
    const Pixel a{1}, b{2}, c{3}, d{4}, e{5}, f{6};
    const Image source{3, 2, {a, b, c, d, e, f}};
    if (rotated(source, 1) != std::vector<Pixel>{d, a, e, b, f, c}
        || rotated(source, 2) != std::vector<Pixel>{f, e, d, c, b, a}
        || rotated(source, 3) != std::vector<Pixel>{c, f, b, e, a, d})
        throw Failure{"quarter-turn direction test", E_FAIL};
    Image strip{17, 33, {}};
    for (std::uint16_t i = 0; i < 17 * 33; ++i) strip.pixels.push_back({i, i, i, i});
    const Image portrait{strip.height, strip.width, rotated(strip, 1)};
    if (rotated(portrait, 3) != strip.pixels) throw Failure{"partial strip rotation test", E_FAIL};
    std::puts("FP16 rotation tests passed");
}

static void test_conversion() {
    const std::vector<Pixel> samples = {{65535, 0, 0, 65535}, {0, 65535, 0, 65535}, {0, 65535, 65535, 65535}};
    Image image{1, 3, std::vector<Pixel>(samples.size())};
    convert_rows(image, samples, linear_samples(false), 3, 1, 0, 1, 6, true);
    if (image.pixels[0] != pack_half(1.22494018f, -.04205695f, -.01963755f)
        || image.pixels[1] != pack_half(-.22494018f, 1.04205695f, -.07863605f)
        || image.pixels[2] != pack_half(-.22494018f, 1.04205695f, 1.01963755f)
        || image.negative != 3 || image.above_one != 3)
        throw Failure{"Display P3 conversion or orientation test", E_FAIL};

    image = Image{3, 1, std::vector<Pixel>(samples.size()), true};
    convert_rows(image, samples, linear_samples(true), 3, 1, 0, 1, 2, true);
    if (image.pixels[0] != pack_half(-.39835574f, 1.f, 1.f)
        || image.pixels[1] != pack_half(-.39835574f, 1.f, -.04292899f)
        || image.pixels[2] != pack_half(1.39835574f, 0.f, 0.f)
        || image.negative != 2 || image.above_one != 1)
        throw Failure{"Adobe RGB conversion or orientation test", E_FAIL};
    constexpr UINT steps = 1024;
    std::vector<Pixel> ramp;
    for (std::uint16_t i = 0; i < steps; ++i) ramp.push_back({i, i, i, 65535});
    for (bool adobe : {false, true}) {
        image = Image{steps, 1, std::vector<Pixel>(steps), adobe};
        convert_rows(image, ramp, linear_samples(adobe), steps, 1, 0, 1, 1, false);
        std::size_t levels = 1;
        for (UINT i = 1; i < steps; ++i) {
            const auto current = image.pixels[i][0], previous = image.pixels[i - 1][0];
            if (current < previous) throw Failure{"dark ramp monotonicity test", E_FAIL};
            levels += current != previous;
        }
        if (levels <= 255) throw Failure{"dark ramp precision test", E_FAIL};
    }
    std::puts("Display P3 and Adobe RGB FP16 conversion tests passed");
}

int wmain(int argc, wchar_t** argv) {
    const bool test = argc == 2 && std::wcscmp(argv[1], L"--test") == 0;
    const bool rotations = argc == 3 && std::wcscmp(argv[1], L"--verify-rotations") == 0;
    const bool verify = rotations || (argc == 3 && std::wcscmp(argv[1], L"--verify") == 0);
    if ((!verify && argc != 2) || (!test && !verify && argv[1][0] == L'-')) {
        std::fputs("Usage: scRGB-preview.exe [--verify | --verify-rotations] image | --test\n", stderr);
        return 2;
    }

    try {
        if (test) {
            test_conversion();
            test_rotation();
        } else {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            run(argv[argc - 1], verify, rotations);
        }
    } catch (const Failure& error) {
        std::fprintf(stderr, "%s (0x%08lx)\n", error.operation, error.result);
        return 1;
    } catch (const std::exception& error) {
        std::fprintf(stderr, "%s\n", error.what());
        return 1;
    }
    return 0;
}
