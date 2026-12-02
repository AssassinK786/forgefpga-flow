// SPDX-License-Identifier: GPL-3.0-or-later

module \$_DLATCH_PP0_ (input E, input R, input D, output Q);
    \$lut #(.WIDTH(4), .LUT(16'h5140)) _TECHMAP_REPLACE_ (.A({Q, D, E, R}), .Y(Q));
endmodule
