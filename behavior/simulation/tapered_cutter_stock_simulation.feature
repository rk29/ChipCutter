@simulation
Feature: Tapered Cutter Stock Simulation, Groove-Width Metrology, and Standalone G-Code Backplot
  As a CNC Machinist
  I want top-down, volumetric, and 4th-axis rotary stock simulations on both CPU and GPU — as well as standalone G-code backplot — to carve the exact physical taper profile of narrow engraving bits and tapered ball-nose cutters
  So that simulated groove widths, steep-wall clearances, and crash checks match the real cutting tool

  Scenario Outline: CPU and GPU <sim_mode> stock simulation carve matching theoretical groove width for a <cutter> cutter
    Given a variable "cut_depth" with an arbitrary value between 0.6 and 1.8
    And a pure-2d setup with rectangular-box stock
    And a single-slot engraving pass using a <cutter> cutter at depth $cut_depth mm
    And toolpaths have been generated for the setup
    And simulation engine is configured to <sim_mode>
    And simulation resolution is configured to <res_tier>
    And a CPU stock simulation baseline has been recorded for the setup
    And simulation compute backend is configured to gpu
    When I run stock simulation
    Then the simulated groove top width matches the theoretical <cutter> width at depth $cut_depth mm
    And GPU-accelerated <sim_mode> stock simulation matches standard remaining-stock volume within tolerance

    Examples:
      | cutter            | sim_mode      | res_tier |
      | narrow-v-bit      | top-down-25d  | standard |
      | narrow-v-bit      | volumetric-3d | fast     |
      | tapered-ball-nose | top-down-25d  | standard |
      | tapered-ball-nose | volumetric-3d | fast     |

  Scenario: Standalone G-code backplot preserves header taper angle and tip diameter for a tapered ball-nose program
    Given a variable "taper_deg" with an arbitrary value between 3.0 and 12.0
    And a variable "tip_dia" with an arbitrary value between 0.4 and 1.2
    And a standalone G-code program with a tapered-ball-nose header using tip diameter $tip_dia mm and taper angle $taper_deg degrees
    When I run standalone G-code backplot verification
    Then the resolved backplot cutter is a tapered-ball-nose cutter with tip diameter $tip_dia mm
    And the resolved backplot cutter has taper angle $taper_deg degrees
    And standalone G-code backplot reports zero critical crash errors

  Scenario: 4th-axis rotary stock simulation matches between CPU and GPU for a tapered ball-nose cutter
    Given a cylindrical-boss 3D model
    And a 4th-axis rotary setup with cylindrical stock
    And a rotary-finishing operation with a tapered-ball-nose cutter
    And toolpaths have been generated for the setup
    And simulation engine is configured to rotary-4-axis
    And a CPU stock simulation baseline has been recorded for the setup
    And simulation compute backend is configured to gpu
    When I run stock simulation
    Then rotary stock simulation reports positive material removal and zero critical errors
    And GPU-accelerated rotary stock simulation matches standard remaining-stock volume within tolerance
