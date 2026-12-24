@ignore @cam @pocket
Feature: Open 2D Pocket from a Single Vertical Face
  As a CNC Machinist
  I want to select a single vertical planar or cylindrical face for a 2D Pocket or 2D Adaptive operation without creating a closed sketch loop
  So that I can clear open stock margins, round off rectangular bar ends, and machine open cylindrical notches directly from stock geometry with zero gouges

  Scenario: Open 2D pocket from a single vertical planar face clears the air side of the stock without gouging the part
    Given a variable "overhang" with an arbitrary value between 6.0 and 14.0
    And a vertical-step-block 3D model
    And a 3-axis setup with rectangular-box stock extending $overhang mm past the vertical wall
    And a 2d-pocket operation with a flat-endmill cutter selecting the single vertical planar face
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the vertical-face open pocket enters from free air outside the stock boundary
    And simulated stock removes the $overhang mm air-side stock margin down to the vertical wall bottom height
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario Outline: Rounding a bar end from a single convex cylindrical vertical face with <operation> using <strategy> clears the corners without cusps
    Given a rounded-end-bar 3D model
    And a 3-axis setup with rectangular-box stock enclosing the bar
    And a <operation> operation with a flat-endmill cutter selecting the single convex vertical cylindrical end face
    And the operation uses <strategy>
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the vertical-face open pocket enters from free air outside the stock boundary
    And simulated stock removes both rectangular bar-end corners past arc tangency with zero residual corner cusps
    And setup stock simulation reports zero critical-crashes-or-gouges

    Examples:
      | operation   | strategy               |
      | 2d-pocket   | vertical-wall-contour  |
      | 2d-pocket   | vertical-wall-zig-zag  |
      | 2d-adaptive | vertical-wall-adaptive |

  Scenario: Open 2D pocket from a single concave cylindrical vertical face clears the open notch mouth from outside stock
    Given an open-cylindrical-notch 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter selecting the single concave vertical cylindrical notch face
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the vertical-face open pocket enters from free air outside the stock boundary
    And simulated stock clears the concave cylindrical notch cavity down to its floor height
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Selecting a sloped non-vertical face for a 2D pocket fails with an unsupported-face-orientation error
    Given a sloped-chamfer-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter selecting the sloped face
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with an unsupported-pocket-face-orientation CAM error
