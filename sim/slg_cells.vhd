-- SPDX-License-Identifier: GPL-3.0-or-later

-- VHDL Behavioral simulation models of the SLG47910 primitives for sim.sh

-- A design declares the component as usual, but in simulation this model is used:
--
--   component SLG_PLL is
--       generic (FBDIV, REFDIV, POSTDIV1, POSTDIV2, BYPASS, REF_CLK_SEL : integer);
--       port (EN : in std_logic; CLKOUT, LOCK : out std_logic);
--   end component;

library ieee;
use ieee.std_logic_1164.all;

-- The reference clock is the 50 MHz on-chip oscillator.
-- CLKOUT runs at 50 MHz * FBDIV / (REFDIV * POSTDIV1 * POSTDIV2), or at 50 MHz with BYPASS=1
-- LOCK rises after LOCK_CYCLES cycles of CLKOUT
-- The real-world lock-time for the chip is not modelled here.
entity SLG_PLL is
    generic (
        FBDIV       : integer := 40;
        REFDIV      : integer := 2;
        POSTDIV1    : integer := 4;
        POSTDIV2    : integer := 2;
        BYPASS      : integer := 0;
        REF_CLK_SEL : integer := 0;
        LOCK_CYCLES : integer := 32
    );
    port (
        EN     : in  std_logic;
        CLKOUT : out std_logic := '0';
        LOCK   : out std_logic := '0'
    );
end entity;

architecture sim of SLG_PLL is
    constant REF_PERIOD : time := 20 ns;

    function half_period return time is begin

        if BYPASS /= 0 then
            return REF_PERIOD / 2;
        end if;

        return REF_PERIOD * (REFDIV * POSTDIV1 * POSTDIV2) / FBDIV / 2;
    end function;

begin
    assert REF_CLK_SEL = 0
        report "SLG_PLL: REF_CLK_SEL=" & integer'image(REF_CLK_SEL) &
               " is simulated with the 50 MHz oscillator as reference"
        severity note;

    process
        variable clk    : std_logic := '0';
        variable cycles : integer   := 0;
    begin

        if EN /= '1' then
            clk := '0';
            cycles := 0;
            CLKOUT <= '0';
            LOCK <= '0';
            wait until EN = '1';
        end if;

        wait for half_period;

        if EN = '1' then
            clk := not clk;
            CLKOUT <= clk;

            if clk = '1' then
                if cycles < LOCK_CYCLES then cycles := cycles + 1;
                else LOCK <= '1';
                end if;
            end if;

        end if;
    end process;
end architecture;
