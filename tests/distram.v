// SPDX-License-Identifier: GPL-3.0-or-later

module top(
    input clk,
    output OSC_CTRL_EN,
    output [7:0] q
);
    assign OSC_CTRL_EN = 1'b1;

    reg [9:0] cnt = 0;
    always @(posedge clk) cnt <= cnt + 1'b1;
    wire [6:0] a = cnt[6:0];
    wire [5:0] dp = cnt[5:0] ^ 6'h15;
    wire we = cnt[8];
    wire d = cnt[9];

    wire o32s, o64s, o128s, spo32d, dpo32d, spo64d, dpo64d;
    RAM32X1S #(.INIT(32'hA5C3_691E)) u32s (
        .WCLK(clk), .WE(we), .D(d), .O(o32s),
        .A0(a[0]), .A1(a[1]), .A2(a[2]), .A3(a[3]), .A4(a[4])
    );
    RAM64X1S #(.INIT(64'hCAFE_BABE_1234_5678)) u64s (
        .WCLK(clk), .WE(we), .D(d), .O(o64s),
        .A0(a[0]), .A1(a[1]), .A2(a[2]), .A3(a[3]), .A4(a[4]), .A5(a[5])
    );
    RAM128X1S #(.INIT(128'hDEADBEEF_01234567_89ABCDEF_F0E1D2C3)) u128s (
        .WCLK(clk), .WE(we), .D(d), .O(o128s),
        .A0(a[0]), .A1(a[1]), .A2(a[2]), .A3(a[3]), .A4(a[4]), .A5(a[5]), .A6(a[6])
    );
    RAM32X1D #(.INIT(32'h3C96_5A0F)) u32d (
        .WCLK(clk), .WE(we), .D(d), .SPO(spo32d), .DPO(dpo32d),
        .A0(a[0]), .A1(a[1]), .A2(a[2]), .A3(a[3]), .A4(a[4]),
        .DPRA0(dp[0]), .DPRA1(dp[1]), .DPRA2(dp[2]), .DPRA3(dp[3]), .DPRA4(dp[4])
    );
    RAM64X1D #(.INIT(64'h0F1E_2D3C_4B5A_6978)) u64d (
        .WCLK(clk), .WE(we), .D(d), .SPO(spo64d), .DPO(dpo64d),
        .A0(a[0]), .A1(a[1]), .A2(a[2]), .A3(a[3]), .A4(a[4]), .A5(a[5]),
        .DPRA0(dp[0]), .DPRA1(dp[1]), .DPRA2(dp[2]), .DPRA3(dp[3]), .DPRA4(dp[4]), .DPRA5(dp[5])
    );

    // Behavioral 64x8 async-read dual-port RAM -> inferred as 8 x RAM64X1D
    reg [7:0] mem [0:63];
    integer i;
    initial for (i = 0; i < 64; i = i + 1) mem[i] = i[7:0] ^ 8'hA5;
    always @(posedge clk)
        if (we) mem[a[5:0]] <= {cnt[7:1], d};
    wire [7:0] rdata = mem[dp];

    assign q = rdata ^ {1'b0, o32s, o64s, o128s, spo32d, dpo32d, spo64d, dpo64d};
endmodule
