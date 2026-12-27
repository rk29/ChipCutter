@ignore @project @persistence
Feature: Project Creation, Save As Path Normalization, and Filtered Generation Parity
  As a CNC Machinist
  I want creating new projects with machine defaults, saving projects to another directory, and running filtered single-operation toolpath generation to behave identically across desktop, command-line, and automation interfaces
  So that new projects preserve rotary defaults and stock alignment, Save As never breaks model, sketch, or custom font paths, and filtered generation never alters unrelated operations

  Scenario: Creating a new project for a rotary-capable machine applies rotary chuck dimensions and a 4th-axis post-processor
    Given a variable "stock_len" with an arbitrary value between 60 and 120
    And a variable "stock_diam" with an arbitrary value between 20 and 45
    When I create a new project for a rotary-capable machine with cylindrical stock $stock_len by $stock_diam mm
    Then the active project uses the rotary-capable machine profile
    And the initial setup uses a 4th-axis rotary post-processor profile
    And the initial setup rotary chuck dimensions match the machine profile
    And the initial setup stock Z alignment uses the default origin policy

  Scenario: Creating a new project with fixed-box stock dimensions applies machine defaults without forcing centered Z alignment
    Given a variable "box_x" with an arbitrary value between 60 and 120
    And a variable "box_y" with an arbitrary value between 50 and 100 that is not equal to $box_x
    And a variable "box_z" with an arbitrary value between 12 and 30
    When I create a new project for a 3-axis machine with fixed-box stock $box_x by $box_y by $box_z mm
    Then the active project uses the 3-axis machine profile
    And the initial setup stock dimensions equal $box_x by $box_y by $box_z mm
    And the initial setup stock Z alignment uses the default top-aligned policy

  Scenario: Saving a project to another directory normalizes model, sketch asset, and custom font paths and sorts cutters deterministically
    Given a project with a part model, a vector sketch asset, a custom TrueType font sketch, and unsorted embedded cutters
    When I save the project to a sibling output directory via Save As
    Then the saved project model path resolves relative to the new output directory
    And the saved sketch asset path resolves relative to the new output directory
    And the saved custom TrueType font path resolves relative to the new output directory
    And the saved project cutting tools are ordered deterministically by identifier

  Scenario: Filtered operation generation builds only the requested operation and its required upstream rest dependencies without suppressing unrelated operations
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses sharp-corner-pocket
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And an independent facing operation with a flat-endmill cutter
    When I run filtered toolpath generation targeting only the downstream rest machining operation
    Then the targeted downstream rest machining operation has a generated toolpath
    And its required upstream roughing pocket operation has a generated toolpath
    And the unrelated facing operation remains unsuppressed
    And the unrelated facing operation remains out of date without a generated toolpath

  Scenario Outline: Submitting an invalid <fault> project creation or filtered generation request fails with a specific error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit an invalid <fault> project creation or filtered generation request
    Then the project creation or filtered generation request is rejected with a <fault> error

    Examples:
      | fault                       |
      | blank-new-project-name      |
      | unknown-new-project-machine |
      | unknown-filtered-op-id      |

  Scenario: Undoing after Save As reverses the preceding setup rename without treating the save as an Undo step
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And the setup has been renamed to an updated title
    And the project has been saved to a sibling output directory via Save As
    When I invoke Undo
    Then the setup name reverts to its original title
