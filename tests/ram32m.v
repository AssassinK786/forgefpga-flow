// Regression test: RAM32M quad-port 32x2-bit distributed RAM + dense L1 site reservation.
module top(
    input clk,
    output osc_en,
    input we,
    output [3:0] out
);
    assign osc_en = 1'b1;

    reg [9:0] cnt = 10'd0;
    always @(posedge clk) cnt <= cnt + 1'b1;

    wire [1:0] doa, dob, doc, dod;
    RAM32M #(
        .INIT_A(64'hFEDC_BA98_7654_3210),
        .INIT_B(64'h0123_4567_89AB_CDEF),
        .INIT_C(64'hAAAA_5555_CCCC_3333),
        .INIT_D(64'hDEAD_BEEF_CAFE_BABE)
    ) u_r32m (
        .DOA(doa), .DOB(dob), .DOC(doc), .DOD(dod),
        .ADDRA(cnt[4:0]),
        .ADDRB(cnt[5:1]),
        .ADDRC(cnt[6:2]),
        .ADDRD({cnt[4], cnt[7:4]}),
        .DIA(cnt[1:0]),
        .DIB(cnt[3:2]),
        .DIC(cnt[5:4]),
        .DID(cnt[7:6]),
        .WCLK(clk),
        .WE(we)
    );

    // Extra RAMs to exercise L1 site reservation under logic pressure.
    wire [7:0] extra_o;
    genvar i;
    generate
        for (i = 0; i < 8; i = i + 1) begin : gen_x
            RAM32X1S #(.INIT(32'h1357_9BDF ^ i)) u_x (
                .O(extra_o[i]),
                .A0(cnt[0]), .A1(cnt[1]), .A2(cnt[2]), .A3(cnt[3]), .A4(cnt[4]),
                .D(cnt[i]), .WCLK(clk), .WE(we)
            );
        end
    endgenerate

    assign out = {^extra_o, doa[0] ^ dob[1], doc[0] ^ dod[1], doa[1] ^ doc[1]};
endmodule
