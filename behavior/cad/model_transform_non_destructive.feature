@cad @transform
Feature: Non-Destructive Model Orientation, Scaling, and Placement Transforms
  As a CNC Machinist
  I want to apply orientation, uniform scaling, and placement transforms without modifying source files on disk
  So that I can position and scale imported parts safely and reject invalid scale factors

  Scenario: Applying non-destructive orientation, uniform scaling, and placement transforms updates imported part bounds without modifying the source file on disk
    Given a variable "w" with an arbitrary value between 40 and 80
    And a variable "d" with an arbitrary value between 28 and 60 that is not equal to $w
    And a variable "h" with an arbitrary value between 10 and 24
    And a variable "scale" with an arbitrary value between 0.5 and 2
    And a variable "tx" with an arbitrary value between -30 and 30
    And a variable "ty" with an arbitrary value between -30 and 30 that is not equal to $tx
    And a CAD model file of size $w by $d by $h mm saved on disk
    When I load the model with uniform scale $scale and translation $tx, $ty mm
    Then the imported model bounds reflect scale $scale and translation $tx, $ty mm within geometric tolerance
    And the source CAD file on disk remains byte-for-byte unchanged

  Scenario Outline: Applying a <scale_kind> model scale factor is rejected with non-positive-model-scale
    Given a CAD model file saved on disk with generated dimensions
    When I attempt to apply a <scale_kind> model scale factor
    Then model transform validation rejects with non-positive-model-scale

    Examples:
      | scale_kind     |
      | zero-scale     |
      | negative-scale |
