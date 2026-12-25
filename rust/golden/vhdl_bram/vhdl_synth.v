module top
  (input  clk,
   input  we,
   output clk_en,
   output [7:0] q,
   output neg_bit);
  reg [8:0] addr;
  reg neg_reg;
  localparam n5_o = 1'b1;
  wire [8:0] n10_o;
  wire [7:0] n15_o;
  wire [7:0] n17_o;
  wire n32_o;
  reg [8:0] n37_q;
  reg n38_q;
  reg [7:0] n41_data; // mem_rd
  assign clk_en = n5_o;
  assign q = n41_data;
  assign neg_bit = neg_reg;
  /* <repo>/tests/vhdl_bram.vhd:19:12  */
  always @*
    addr = n37_q; // (isignal)
  initial
    addr = 9'b000000000;
  /* <repo>/tests/vhdl_bram.vhd:20:12  */
  always @*
    neg_reg = n38_q; // (isignal)
  initial
    neg_reg = 1'b0;
  /* <repo>/tests/vhdl_bram.vhd:27:26  */
  assign n10_o = addr + 9'b000000001;
  /* <repo>/tests/vhdl_bram.vhd:29:63  */
  assign n15_o = addr[7:0];
  /* <repo>/tests/vhdl_bram.vhd:29:77  */
  assign n17_o = n15_o ^ 8'b10100101;
  /* <repo>/tests/vhdl_bram.vhd:38:28  */
  assign n32_o = addr[0];
  /* <repo>/tests/vhdl_bram.vhd:26:9  */
  always @(posedge clk)
    n37_q <= n10_o;
  initial
    n37_q = 9'b000000000;
  /* <repo>/tests/vhdl_bram.vhd:37:9  */
  always @(negedge clk)
    n38_q <= n32_o;
  initial
    n38_q = 1'b0;
  /* <repo>/tests/vhdl_bram.vhd:31:22  */
  reg [7:0] mem[511:0] ; // memory
  always @(posedge clk)
    if (1'b1)
      n41_data <= mem[addr];
  always @(posedge clk)
    if (we)
      mem[addr] <= n17_o;
  /* <repo>/tests/vhdl_bram.vhd:31:22  */
  /* <repo>/tests/vhdl_bram.vhd:29:21  */
endmodule

